//! Branch tree panel (port of git4idea's branches dashboard):
//! HEAD, Local / Remote (per remote) / Tags, folders split on `/`,
//! current branch and favorites first, ahead/behind counters.

use std::collections::BTreeMap;

use eframe::egui;
use git_core::ops::ResetMode;
use git_core::refs::{Branch, RefKind};

use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::settings::Settings;
use crate::ui::dialogs::{self, Dialog};

#[derive(Clone)]
struct Item {
    /// Short ref name used by git, e.g. `feat/x`, `origin/feat/x`, `v1.0`.
    name: String,
    /// Path inside its group (remote branches drop the remote prefix).
    path: String,
    kind: RefKind,
    current: bool,
    favorite: bool,
    ahead: u32,
    behind: u32,
    gone: bool,
    upstream: Option<String>,
    target: String,
    remote: Option<String>,
}

#[derive(Default)]
struct Folder {
    folders: BTreeMap<String, Folder>,
    leaves: Vec<(String, Item)>,
}

impl Folder {
    fn insert(&mut self, item: Item) {
        let segs: Vec<String> = item.path.split('/').map(str::to_string).collect();
        let mut node = self;
        for s in &segs[..segs.len() - 1] {
            node = node.folders.entry(s.clone()).or_default();
        }
        node.leaves.push((segs[segs.len() - 1].clone(), item));
    }

    fn sort(&mut self) {
        self.leaves.sort_by(|(a, ia), (b, ib)| {
            ib.current
                .cmp(&ia.current)
                .then(ib.favorite.cmp(&ia.favorite))
                .then(a.cmp(b))
        });
        for f in self.folders.values_mut() {
            f.sort();
        }
    }

    fn has_favorite(&self) -> bool {
        self.leaves.iter().any(|(_, i)| i.favorite || i.current) || self.folders.values().any(Folder::has_favorite)
    }
}

enum Action {
    Filter(Option<String>),
    /// Single click on a branch / tag leaf (filter, or open the split panel).
    Click { name: String, current: bool },
    Op(Op),
    Dialog(Dialog),
    WorktreeDiff(String),
    ToggleFavorite(String),
    Copy(String),
}

pub fn show(ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings) {
    let Some(data) = view.log.data.as_ref() else {
        ui.weak("Loading branches…");
        return;
    };
    let refs = &data.refs;
    let root = view.root.clone();
    let make = |b: &Branch, kind: RefKind, remote: Option<&str>| Item {
        name: b.name.clone(),
        path: match remote {
            Some(r) => b.name[r.len() + 1..].to_string(),
            None => b.name.clone(),
        },
        kind,
        current: b.is_current,
        favorite: settings.is_favorite(&root, &b.name),
        ahead: b.ahead,
        behind: b.behind,
        gone: b.upstream_gone,
        upstream: b.upstream.clone(),
        target: b.target.clone(),
        remote: remote.map(str::to_string),
    };
    let local: Vec<Item> = refs.local.iter().map(|b| make(b, RefKind::LocalBranch, None)).collect();
    let mut remote_groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for b in &refs.remote {
        let (r, _) = b.split_remote(&refs.remotes).unwrap_or(("", ""));
        if r.is_empty() {
            continue;
        }
        remote_groups
            .entry(r.to_string())
            .or_default()
            .push(make(b, RefKind::RemoteBranch, Some(r)));
    }
    let tags: Vec<Item> = refs
        .tags
        .iter()
        .map(|t| Item {
            name: t.name.clone(),
            path: t.name.clone(),
            kind: RefKind::Tag,
            current: false,
            favorite: settings.is_favorite(&root, &t.name),
            ahead: 0,
            behind: 0,
            gone: false,
            upstream: None,
            target: t.target.clone(),
            remote: None,
        })
        .collect();
    let current = refs.head.branch_name().map(str::to_string);
    let remote_names: Vec<String> = refs
        .remote
        .iter()
        .map(|b| b.name.clone())
        .collect();
    let remotes = refs.remotes.clone();
    let remote_info = refs.remote_info.clone();
    let selected = view.log.inputs.branch.clone();
    let split = view.split_branch().map(str::to_string);

    let mut actions: Vec<Action> = Vec::new();
    search_field(ui, &mut view.branch_search);
    ui.add_space(10.0);
    let search = view.branch_search.trim().to_lowercase();
    let ctx = Ctx {
        current: current.as_deref(),
        selected: selected.as_deref(),
        split: split.as_deref(),
        remotes: &remotes,
        remote_names: &remote_names,
        pull_modes: settings.pull_modes(),
    };

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let head_label = match &refs.head {
                git_core::refs::Head::Detached { hash } => format!("HEAD (detached at {})", &hash[..8.min(hash.len())]),
                _ => "HEAD (Current Branch)".to_string(),
            };
            let head_sel = selected.as_deref() == Some("HEAD");
            let secondary = crate::theme::var(ui.visuals().dark_mode, "text-secondary");
            let mut job = egui::text::LayoutJob::default();
            job.append(&head_label, 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.5), secondary));
            if row(ui, 0.0, head_sel, Lead::None, job).clicked() {
                actions.push(Action::Filter(if head_sel { None } else { Some("HEAD".into()) }));
            }
            ui.add_space(8.0);
            group(ui, "Local", "grp_local", 0.0, local, &search, &ctx, &mut actions, None);
            ui.add_space(8.0);
            let total: usize = remote_groups.values().map(Vec::len).sum();
            let (open, hdr) = section(ui, "Remote", total, "grp_remote", 0.0, true, !search.is_empty());
            hdr.context_menu(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
                if ui.button("Add Remote…").clicked() {
                    actions.push(Action::Dialog(Dialog::AddRemote {
                        name: if remotes.is_empty() { "origin".into() } else { String::new() },
                        url: String::new(),
                        fetch: true,
                        existing: remotes.clone(),
                    }));
                    ui.close();
                }
                if !remotes.is_empty() && ui.button("Fetch All Remotes").clicked() {
                    actions.push(Action::Op(Op::Fetch));
                    ui.close();
                }
            });
            if open {
                // Every configured remote is listed, even without fetched branches.
                for info in &remote_info {
                    remote_groups.entry(info.name.clone()).or_default();
                }
                for (remote, items) in remote_groups {
                    let info = remote_info.iter().find(|i| i.name == remote);
                    group(ui, &remote, &format!("grp_remote_{remote}"), 8.0, items, &search, &ctx, &mut actions, info);
                }
            }
            ui.add_space(8.0);
            group(ui, "Tags", "grp_tags", 0.0, tags, &search, &ctx, &mut actions, None);
        });

    for a in actions {
        // Selecting a branch/tag/HEAD always brings the Commits view to the center.
        if matches!(a, Action::Filter(_) | Action::Click { .. }) && view.tab != Tab::Log {
            view.tab = Tab::Log;
            view.diff = None;
            view.commit_selection = None;
        }
        match a {
            Action::Filter(f) => {
                view.close_split();
                view.log.inputs.branch = f;
                view.apply_filter();
            }
            Action::Click { name, current: is_current } => {
                if split.as_deref() == Some(name.as_str()) {
                    // Clicking the split branch again closes the panel.
                    view.close_split();
                    view.log.inputs.branch = None;
                    view.apply_filter();
                } else if settings.branch_click_split && !is_current {
                    view.open_split(name, current.clone().unwrap_or_else(|| "HEAD".into()));
                } else {
                    // Current checkout (or split disabled): plain filter toggle, no split panel.
                    let toggle_off = split.is_none() && selected.as_deref() == Some(name.as_str());
                    view.close_split();
                    view.log.inputs.branch = if toggle_off { None } else { Some(name) };
                    view.apply_filter();
                }
            }
            Action::Op(op) => view.run(op),
            Action::Dialog(d) => view.dialog = Some(d),
            Action::WorktreeDiff(rev) => {
                view.jobs.load_worktree_diff(rev.clone());
                view.dialog = Some(Dialog::WorktreeDiff { rev, files: None });
            }
            Action::ToggleFavorite(n) => settings.toggle_favorite(&root, &n),
            Action::Copy(s) => ui.ctx().copy_text(s),
        }
    }
}

struct Ctx<'a> {
    current: Option<&'a str>,
    selected: Option<&'a str>,
    /// Branch shown in the split panel.
    split: Option<&'a str>,
    remotes: &'a [String],
    remote_names: &'a [String],
    pull_modes: Vec<(&'static str, git_core::ops::PullMode)>,
}

/// Uppercase section header with its count (prototype sidebar style).
pub fn section_title(ui: &egui::Ui, title: &str, count: usize) -> egui::text::LayoutJob {
    let weak = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::proportional(11.0);
    let mut fmt = egui::TextFormat::simple(font.clone(), weak);
    fmt.extra_letter_spacing = 0.6;
    job.append(&title.to_uppercase(), 0.0, fmt);
    job.append(&format!("  {count}"), 0.0, egui::TextFormat::simple(font, weak.gamma_multiply(0.7)));
    job
}

/// Search field: white input with a leading magnifier, 8px corners.
fn search_field(ui: &mut egui::Ui, text: &mut String) {
    let dark = ui.visuals().dark_mode;
    let resp = ui
        .scope(|ui| {
            let v = &mut ui.visuals_mut().widgets;
            for w in [&mut v.inactive, &mut v.hovered, &mut v.active] {
                w.corner_radius = egui::CornerRadius::same(8);
            }
            v.inactive.bg_stroke = egui::Stroke::new(1.0, crate::theme::var(dark, "input-border"));
            v.hovered.bg_stroke = egui::Stroke::new(1.0, crate::theme::var(dark, "input-border"));
            ui.visuals_mut().extreme_bg_color = crate::theme::var(dark, "input-bg");
            ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text("Branch or tag")
                    .font(egui::FontId::proportional(12.0))
                    .margin(egui::Margin { left: 30, right: 28, top: 4, bottom: 4 })
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    ui.painter().text(
        resp.rect.left_center() + egui::vec2(15.0, 0.0),
        egui::Align2::CENTER_CENTER,
        "\u{f002}",
        egui::FontId::proportional(11.5),
        muted(ui),
    );
    if !text.is_empty() {
        let rect = egui::Rect::from_center_size(
            resp.rect.right_center() - egui::vec2(14.0, 0.0),
            egui::vec2(18.0, 18.0),
        );
        let btn = ui.interact(rect, resp.id.with("reset"), egui::Sense::click());
        let color = if btn.hovered() { ui.visuals().strong_text_color() } else { muted(ui) };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "\u{f00d}",
            egui::FontId::proportional(11.5),
            color,
        );
        if btn.on_hover_text("Reset filter").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            text.clear();
            resp.request_focus();
        }
    }
}

fn muted(ui: &egui::Ui) -> egui::Color32 {
    crate::theme::var(ui.visuals().dark_mode, "text-muted")
}

/// Leading decoration of a sidebar row.
enum Lead {
    None,
    /// Disclosure triangle (open?) followed by a folder glyph.
    Folder(bool),
    /// Disclosure triangle only (section headers).
    Chevron(bool),
    /// A glyph in the given color.
    Glyph(&'static str, egui::Color32),
    /// Green check in a tinted circle (current checkout).
    Check,
}

const ROW_H: f32 = 24.0;

/// One sidebar row: rounded hover, white elevated card when `active`.
fn row(ui: &mut egui::Ui, indent: f32, active: bool, lead: Lead, job: egui::text::LayoutJob) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), egui::Sense::click());
    let painter = ui.painter_at(rect.expand(2.0));
    let rect = rect.shrink2(egui::vec2(0.0, 0.0));
    let card = egui::Rect::from_min_max(egui::pos2(rect.left() + indent, rect.top()), rect.max);
    if active {
        let shadow = egui::Shadow { offset: [0, 1], blur: 2, spread: 0, color: egui::Color32::from_black_alpha(if dark { 90 } else { 14 }) };
        painter.add(shadow.as_shape(card, 6));
        painter.rect(
            card,
            6.0,
            crate::theme::var(dark, "sidebar-active-bg"),
            egui::Stroke::new(1.0, crate::theme::var(dark, "ctrl-border")),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_filled(card, 6.0, crate::theme::var(dark, "sidebar-hover"));
    }
    let cy = rect.center().y;
    let mut x = card.left() + 6.0;
    let mc = muted(ui);
    let tri = |x: f32, open: bool| {
        let pts = if open {
            vec![egui::pos2(x - 3.5, cy - 2.0), egui::pos2(x + 3.5, cy - 2.0), egui::pos2(x, cy + 2.5)]
        } else {
            vec![egui::pos2(x - 2.0, cy - 3.5), egui::pos2(x + 2.5, cy), egui::pos2(x - 2.0, cy + 3.5)]
        };
        painter.add(egui::Shape::convex_polygon(pts, mc, egui::Stroke::NONE));
    };
    match lead {
        Lead::None => {}
        Lead::Chevron(open) => {
            tri(x + 3.0, open);
            x += 13.0;
        }
        Lead::Folder(open) => {
            tri(x + 3.0, open);
            x += 13.0;
            painter.text(egui::pos2(x, cy), egui::Align2::LEFT_CENTER, "\u{f07b}", egui::FontId::proportional(12.0), mc);
            x += 20.0;
        }
        Lead::Glyph(g, c) => {
            painter.text(egui::pos2(x + 6.0, cy), egui::Align2::CENTER_CENTER, g, egui::FontId::proportional(11.5), c);
            x += 19.0;
        }
        Lead::Check => {
            let green = crate::theme::sys::green(dark);
            let c = egui::pos2(x + 6.0, cy);
            painter.circle_filled(c, 7.0, green.gamma_multiply(0.16));
            painter.text(c, egui::Align2::CENTER_CENTER, "\u{f00c}", egui::FontId::proportional(8.5), green);
            x += 19.0;
        }
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text_rect = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(card.right() - 6.0, rect.bottom()));
    ui.painter_at(text_rect).galley(egui::pos2(x, cy - galley.size().y / 2.0), galley, ui.visuals().text_color());
    resp
}

/// Disclosure state of a sidebar node, persisted across runs.
fn is_open(ui: &egui::Ui, id: &str, default: bool) -> bool {
    ui.data_mut(|d| *d.get_persisted_mut_or(egui::Id::unique(("sidebar_open", id)), default))
}

fn toggle(ui: &egui::Ui, id: &str, default: bool) {
    ui.data_mut(|d| {
        let v = d.get_persisted_mut_or(egui::Id::unique(("sidebar_open", id)), default);
        *v = !*v;
    });
}

/// Uppercase section header (LOCAL 11) with a disclosure triangle; returns whether it is open.
fn section(ui: &mut egui::Ui, title: &str, count: usize, id: &str, indent: f32, default: bool, force: bool) -> (bool, egui::Response) {
    let open = force || is_open(ui, id, default);
    let mc = muted(ui);
    let mut job = egui::text::LayoutJob::default();
    let mut f = egui::TextFormat::simple(egui::FontId::proportional(10.5), mc);
    f.extra_letter_spacing = 0.8;
    job.append(&title.to_uppercase(), 0.0, f);
    job.append(&count.to_string(), 6.0, egui::TextFormat::simple(egui::FontId::proportional(10.5), mc.gamma_multiply(0.75)));
    let r = ui.scope(|ui| row(ui, indent, false, Lead::Chevron(open), job)).inner;
    // Section headers only dim on hover (no row highlight is painted for them by design).
    if r.clicked() && !force {
        toggle(ui, id, default);
    }
    (open, r)
}

#[allow(clippy::too_many_arguments)]
fn group(
    ui: &mut egui::Ui,
    title: &str,
    id: &str,
    indent: f32,
    items: Vec<Item>,
    search: &str,
    ctx: &Ctx,
    actions: &mut Vec<Action>,
    remote: Option<&git_core::refs::Remote>,
) {
    let header_menu = |r: egui::Response, actions: &mut Vec<Action>| {
        if let Some(rem) = remote {
            let r = r.on_hover_text(rem.url.clone());
            r.context_menu(|ui| remote_menu(ui, rem, ctx, actions));
        }
    };
    if !search.is_empty() {
        let mut matches: Vec<Item> = items
            .into_iter()
            .filter(|i| i.name.to_lowercase().contains(search))
            .collect();
        if matches.is_empty() {
            return;
        }
        matches.sort_by(|a, b| a.name.cmp(&b.name));
        let (_, r) = section(ui, title, matches.len(), id, indent, true, true);
        header_menu(r, actions);
        for item in &matches {
            leaf(ui, indent + 8.0, &item.path, item, ctx, actions);
        }
        return;
    }
    let (open, r) = section(ui, title, items.len(), id, indent, title != "Tags", false);
    header_menu(r, actions);
    if !open {
        return;
    }
    let mut root = Folder::default();
    for i in items {
        root.insert(i);
    }
    root.sort();
    folder(ui, &root, id, indent + 8.0, ctx, actions);
}

fn folder(ui: &mut egui::Ui, f: &Folder, id: &str, indent: f32, ctx: &Ctx, actions: &mut Vec<Action>) {
    for (name, sub) in &f.folders {
        let sub_id = format!("{id}/{name}");
        let default = sub.has_favorite();
        let open = is_open(ui, &sub_id, default);
        let mut job = egui::text::LayoutJob::default();
        job.append(name, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.5), ui.visuals().text_color()));
        if row(ui, indent, false, Lead::Folder(open), job).clicked() {
            toggle(ui, &sub_id, default);
        }
        if open {
            folder(ui, sub, &sub_id, indent + 14.0, ctx, actions);
        }
    }
    for (label, item) in &f.leaves {
        leaf(ui, indent, label, item, ctx, actions);
    }
}

fn leaf(ui: &mut egui::Ui, indent: f32, label: &str, item: &Item, ctx: &Ctx, actions: &mut Vec<Action>) {
    let dark = ui.visuals().dark_mode;
    let selected = ctx.selected == Some(item.name.as_str()) || ctx.split == Some(item.name.as_str());
    // The current checkout is shown as the active card while nothing else is selected.
    let active = selected || (item.current && ctx.selected.is_none() && ctx.split.is_none());
    let lead = match (item.current, item.favorite, item.kind) {
        (true, _, _) => Lead::Check,
        (_, true, _) => Lead::Glyph("\u{f005}", crate::theme::sys::yellow(dark)),
        (_, _, RefKind::Tag) => Lead::Glyph("\u{f02b}", crate::theme::sys::orange(dark)),
        _ => Lead::Glyph("\u{f126}", muted(ui)),
    };
    let text_c = if active { crate::theme::var(dark, "text-primary") } else { ui.visuals().text_color() };
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat::simple(egui::FontId::monospace(11.5), text_c));
    let small = egui::FontId::proportional(10.5);
    if item.ahead > 0 {
        job.append(&format!("↑{}", item.ahead), 6.0, egui::TextFormat::simple(small.clone(), crate::theme::sys::green(dark)));
    }
    if item.behind > 0 {
        job.append(&format!("↓{}", item.behind), 4.0, egui::TextFormat::simple(small.clone(), crate::theme::sys::blue(dark)));
    }
    if item.gone {
        job.append("gone", 6.0, egui::TextFormat::simple(small, muted(ui)));
    }
    // Leaves line up with folder names: skip the disclosure triangle's column.
    let r = row(ui, indent + 4.0, active, lead, job);
    let r = r.on_hover_text(match &item.upstream {
        Some(u) => format!("{}\ntracks {u}", item.name),
        None => item.name.clone(),
    });
    if r.double_clicked() {
        actions.push(checkout_action(item, ctx));
    } else if r.clicked() {
        actions.push(Action::Click { name: item.name.clone(), current: item.current });
    }
    r.context_menu(|ui| menu(ui, item, ctx, actions));
}

fn remote_menu(ui: &mut egui::Ui, rem: &git_core::refs::Remote, ctx: &Ctx, actions: &mut Vec<Action>) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let name = &rem.name;
    let mut act = |ui: &mut egui::Ui, label: &str, a: Action| {
        if ui.button(label).clicked() {
            actions.push(a);
            ui.close();
        }
    };
    act(ui, "Fetch", Action::Op(Op::FetchRemote(name.clone())));
    act(ui, "Prune Stale Branches", Action::Op(Op::PruneRemote(name.clone())));
    if let Some(cur) = ctx.current {
        if let Some(mut d) = dialogs::push_dialog_for(cur, None, 0, ctx.remotes) {
            if let Dialog::Push { remote, .. } = &mut d {
                *remote = name.clone();
            }
            act(ui, &format!("Push '{cur}' to '{name}'…"), Action::Dialog(d));
        }
    }
    ui.separator();
    act(
        ui,
        "Edit / Rename…",
        Action::Dialog(Dialog::EditRemote {
            old: name.clone(),
            name: name.clone(),
            url: rem.url.clone(),
            push_url: rem.push_url.clone().unwrap_or_default(),
            orig_url: rem.url.clone(),
            orig_push: rem.push_url.clone().unwrap_or_default(),
            existing: ctx.remotes.to_vec(),
        }),
    );
    act(ui, "Set Default Branch (HEAD)", Action::Op(Op::SetRemoteHead(name.clone())));
    act(ui, "Copy URL", Action::Copy(rem.url.clone()));
    ui.separator();
    act(
        ui,
        "Remove Remote…",
        Action::Dialog(Dialog::Confirm {
            title: "Remove Remote".into(),
            text: format!("Remove remote '{name}' and its remote-tracking branches?"),
            op: Op::RemoveRemote(name.clone()),
            danger: true,
            ok: "Remove".into(),
        }),
    );
}

fn checkout_action(item: &Item, _ctx: &Ctx) -> Action {
    match item.kind {
        RefKind::LocalBranch => Action::Op(Op::Checkout(item.name.clone())),
        RefKind::RemoteBranch => Action::Op(Op::CheckoutTracking {
            local: item.path.clone(),
            remote: item.name.clone(),
        }),
        _ => Action::Op(Op::CheckoutDetached(item.name.clone())),
    }
}

fn menu(ui: &mut egui::Ui, item: &Item, ctx: &Ctx, actions: &mut Vec<Action>) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let current = ctx.current.unwrap_or("HEAD");
    let name = &item.name;
    let local = item.kind == RefKind::LocalBranch;
    let mut pending: Vec<Action> = Vec::new();
    let mut act = |ui: &mut egui::Ui, label: String, a: Action| {
        if ui.button(label).clicked() {
            actions.push(a);
            ui.close();
        }
    };

    // 1. Checkout / create / inspect.
    if !item.current {
        act(ui, "Checkout".into(), checkout_action(item, ctx));
    }
    act(
        ui,
        format!("New Branch from '{name}'…"),
        Action::Dialog(Dialog::NewBranch {
            start: name.clone(),
            start_label: name.clone(),
            name: String::new(),
            checkout: true,
        }),
    );
    act(
        ui,
        "Show Diff with Working Tree".into(),
        Action::WorktreeDiff(if item.kind == RefKind::Tag { name.clone() } else { item.target.clone() }),
    );

    // 2. Sync with the remote.
    let mut sync: Vec<(String, Action)> = Vec::new();
    if local {
        if item.current {
            let single = ctx.pull_modes.len() == 1;
            for (label, mode) in &ctx.pull_modes {
                let text = if single { "Pull".to_string() } else { format!("Pull ({label})") };
                sync.push((text, Action::Op(Op::Pull(*mode))));
            }
        }
        if let Some(up) = &item.upstream {
            if let Some(remote) = ctx.remotes.iter().filter(|r| up.starts_with(&format!("{r}/"))).max_by_key(|r| r.len()) {
                sync.push((
                    "Update".into(),
                    Action::Op(Op::UpdateBranch {
                        branch: name.clone(),
                        remote: remote.clone(),
                        remote_branch: up[remote.len() + 1..].to_string(),
                        current: item.current,
                    }),
                ));
            }
        }
        if let Some(d) = dialogs::push_dialog_for(name, item.upstream.as_deref(), item.ahead, ctx.remotes) {
            sync.push(("Push…".into(), Action::Dialog(d)));
        }
    }
    if item.kind == RefKind::Tag {
        for r in ctx.remotes {
            sync.push((format!("Push Tag to '{r}'"), Action::Op(Op::PushTag { remote: r.clone(), tag: name.clone() })));
        }
    }
    if !sync.is_empty() {
        ui.separator();
        for (label, a) in sync {
            act(ui, label, a);
        }
    }

    // 3. Integrate with the checked-out branch / reset.
    let mut integrate: Vec<(String, Action)> = Vec::new();
    if !item.current && ctx.current.is_some() {
        integrate.push((
            format!("Rebase '{current}' onto '{name}'"),
            Action::Dialog(
                dialogs::confirm(
                    "Rebase",
                    format!("Rebase '{current}' onto '{name}'?"),
                    Op::Rebase { onto: name.clone() },
                    false,
                )
                .expect("dialog"),
            ),
        ));
        integrate.push((
            format!("Merge '{name}' into '{current}'…"),
            Action::Dialog(Dialog::Merge { branch: name.clone(), no_ff: false, squash: false }),
        ));
        integrate.push((
            format!("Reset '{current}' to '{name}'…"),
            Action::Dialog(Dialog::Reset { target: name.clone(), label: name.clone(), mode: ResetMode::Mixed }),
        ));
    }
    if local && item.current {
        let (target, label) = match &item.upstream {
            Some(up) => (up.clone(), up.clone()),
            None => ("HEAD".to_string(), "HEAD".to_string()),
        };
        integrate.push((
            format!("Reset to '{label}'…"),
            Action::Dialog(Dialog::Reset { target, label, mode: ResetMode::Mixed }),
        ));
    }
    if !integrate.is_empty() {
        ui.separator();
        for (label, a) in integrate {
            act(ui, label, a);
        }
    }

    // 4. Upstream tracking.
    if local {
        let candidates: Vec<String> = ctx.remote_names.to_vec();
        {
            ui.separator();
        }
        {
            act(
                ui,
                "Set Upstream…".into(),
                Action::Dialog(Dialog::SetUpstream {
                    branch: name.clone(),
                    upstream: item.upstream.clone().unwrap_or_else(|| {
                        candidates
                            .iter()
                            .find(|c| c.ends_with(&format!("/{name}")))
                            .cloned()
                            .unwrap_or_else(|| {
                                // Not pushed yet: default to <remote>/<same name>.
                                let r = ctx
                                    .remotes
                                    .iter()
                                    .find(|r| *r == "origin")
                                    .or_else(|| ctx.remotes.first());
                                r.map(|r| format!("{r}/{name}")).unwrap_or_default()
                            })
                    }),
                    candidates,
                }),
            );
        }
        if item.upstream.is_some() {
            act(ui, "Unset Upstream".into(), Action::Op(Op::UnsetUpstream { branch: name.clone() }));
        }
    }

    // 5. Rename / delete.
    match item.kind {
        RefKind::LocalBranch => {
            ui.separator();
            if ui.button("Create Bundle…").clicked() {
                ui.close();
                let file = format!("{}.bundle", crate::ui::patch::slug(name));
                if let Some(dest) = crate::ui::patch::save_bundle(&file) {
                    pending.push(Action::Op(Op::CreateBundle { dest, revs: vec![format!("refs/heads/{name}")] }));
                }
            }
            act(
                ui,
                "Rename…".into(),
                Action::Dialog(Dialog::RenameBranch { old: name.clone(), name: name.clone() }),
            );
            if !item.current {
                act(
                    ui,
                    "Delete".into(),
                    Action::Dialog(Dialog::Confirm {
                        title: "Delete Branch".into(),
                        text: format!("Delete local branch '{name}'? Unmerged commits are refused unless you force-delete."),
                        op: Op::DeleteBranch { name: name.clone(), force: false },
                        danger: true,
                        ok: "OK".into(),
                    }),
                );
                act(
                    ui,
                    "Force Delete".into(),
                    Action::Dialog(Dialog::Confirm {
                        title: "Force Delete Branch".into(),
                        text: format!("Force-delete '{name}' even if it has unmerged commits? This cannot be undone from TailGIT."),
                        op: Op::DeleteBranch { name: name.clone(), force: true },
                        danger: true,
                        ok: "OK".into(),
                    }),
                );
            }
        }
        RefKind::RemoteBranch => {
            if let Some(remote) = &item.remote {
                ui.separator();
                act(
                    ui,
                    "Delete Remote Branch".into(),
                    Action::Dialog(Dialog::Confirm {
                        title: "Delete Remote Branch".into(),
                        text: format!("Delete '{}' on remote '{remote}'? This affects everyone using that remote.", item.path),
                        op: Op::DeleteRemoteBranch { remote: remote.clone(), branch: item.path.clone() },
                        danger: true,
                        ok: "OK".into(),
                    }),
                );
            }
        }
        RefKind::Tag => {
            ui.separator();
            act(
                ui,
                "Delete Tag".into(),
                Action::Dialog(Dialog::Confirm {
                    title: "Delete Tag".into(),
                    text: format!("Delete local tag '{name}'?"),
                    op: Op::DeleteTag(name.clone()),
                    danger: true,
                    ok: "OK".into(),
                }),
            );
        }
        RefKind::Head => {}
    }

    // 6. Favorites / copy.
    ui.separator();
    act(
        ui,
        if item.favorite { "Remove from Favorites" } else { "Add to Favorites" }.into(),
        Action::ToggleFavorite(name.clone()),
    );
    act(ui, "Copy Name".into(), Action::Copy(name.clone()));
    act(ui, "Copy Commit Hash".into(), Action::Copy(item.target.clone()));
    actions.extend(pending);
}
