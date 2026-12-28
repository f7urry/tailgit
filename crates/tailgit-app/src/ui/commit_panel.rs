//! Commit tool window: staged / unstaged / untracked / conflicted files and the commit message.

use std::collections::BTreeMap;

use eframe::egui::{self, RichText};
use git_core::status::StatusEntry;

use crate::ops::Op;
use crate::repo::RepoView;
use crate::settings::Settings;
use crate::ui::dialogs::{self, Dialog};
use crate::ui::{file_label, file_label_ex, status_kind};

enum Action {
    Op(Op),
    Dialog(Dialog),
    Diff(StatusEntry, bool),
    Edit(String),
    Compare(StatusEntry, bool),
    Resolve,
    Amend(bool),
}

pub fn show(ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings) {
    let mut actions: Vec<Action> = Vec::new();
    let conflicts: Vec<StatusEntry> = view.conflicts().cloned().collect();
    let staged: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_staged()).cloned().collect();
    let unstaged: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_unstaged()).cloned().collect();
    let untracked: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_untracked()).cloned().collect();
    let selection = view.commit_selection.clone();
    let root = view.root.clone();
    let busy = view.busy.is_some();

    if let Some(e) = &view.status_error {
        ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
    }

    let dark = ui.visuals().dark_mode;
    let v = |k: &str| crate::theme::var(dark, k);
    let muted = v("text-muted");
    let fid = ui.make_persistent_id("commit_file_filter");
    let mut filter: String = ui.data_mut(|d| d.get_temp(fid)).unwrap_or_default();

    egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8))).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        // ---- panel 1: Commit (amend + message + commit buttons)
        let staged_count = format!("{} staged", staged.len());
        if panel_header(ui, "Commit", settings.commit_msg_collapsed, &staged_count) {
            settings.commit_msg_collapsed = !settings.commit_msg_collapsed;
            settings.save();
        }
        if !settings.commit_msg_collapsed {
            // Amend on the left; the commit button and its dropdown on the right.
            ui.horizontal(|ui| {
                let mut amend = view.amend;
                if ui.checkbox(&mut amend, "Amend").changed() {
                    actions.push(Action::Amend(amend));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let can_commit = !busy
                        && conflicts.is_empty()
                        && !view.commit_message.trim().is_empty()
                        && (!staged.is_empty() || view.amend);
                    let commit = |push_after| {
                        Action::Op(Op::Commit { message: view.commit_message.clone(), amend: view.amend, push_after })
                    };
                    // Right-to-left, so the arrow comes first.
                    let more = design_button(ui, "\u{f078}", "", BtnKind::Primary, can_commit).on_hover_text("More commit actions");
                    egui::Popup::menu(&more).show(|ui| {
                        if ui.button("Commit and Push\u{2026}").clicked() {
                            actions.push(commit(true));
                            ui.close();
                        }
                    });
                    let label = if view.amend { "Amend Commit" } else { "Commit" };
                    if design_button(ui, "", label, BtnKind::Primary, can_commit).clicked() {
                        actions.push(commit(false));
                    }
                });
            });
            if !conflicts.is_empty() {
                ui.colored_label(crate::theme::sys::orange(dark), "Resolve conflicts first");
            }
            ui.add_space(2.0);
            egui::Frame::new()
                .fill(v("input-bg"))
                .stroke(egui::Stroke::new(1.0, v("input-border")))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("msg_scroll").max_height(110.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut view.commit_message)
                                .hint_text("Commit message")
                                .font(egui::FontId::monospace(12.0))
                                .frame(egui::Frame::NONE)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
        }
        ui.add_space(4.0);
        let r = ui.max_rect();
        ui.painter().hline(r.x_range(), ui.cursor().top(), egui::Stroke::new(1.0, v("border")));
        ui.add_space(6.0);

        // ---- panel 2: Changes (toolbar + file sections)
        let total = conflicts.len() + staged.len() + unstaged.len() + untracked.len();
        let file_count = format!("{total} files");
        let mut tree = settings.commit_files_tree;
        // Tree mode: Some(true) = expand every folder this frame, Some(false) = collapse every folder.
        let mut force: Option<bool> = None;
        let collapsed = settings.commit_files_collapsed;
        let has_tracked = !staged.is_empty() || !unstaged.is_empty();
        let has_staged = !staged.is_empty();
        if panel_header(ui, "Changes", collapsed, &file_count) {
            settings.commit_files_collapsed = !settings.commit_files_collapsed;
            settings.save();
        }
        if settings.commit_files_collapsed {
            return;
        }

        // ---- toolbar: view dropdown on the left; stage, unstage, rollback and patch on the right
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let glyph = if tree { "\u{f0e8}" } else { "\u{f03a}" };
            let view_button = icon_button(ui, &format!("{glyph}  \u{f078}"), true).on_hover_text("View as");
            egui::Popup::menu(&view_button).show(|ui| {
                for (is_tree, label) in [(false, "\u{f03a}  Flat view"), (true, "\u{f0e8}  Tree view")] {
                    if ui.selectable_label(tree == is_tree, label).clicked() {
                        tree = is_tree;
                        ui.close();
                    }
                }
            });
            if tree {
                for (open, glyph, hover) in [(true, "\u{f103}", "Expand all folders"), (false, "\u{f102}", "Collapse all folders")] {
                    if icon_button(ui, glyph, true).on_hover_text(hover).clicked() {
                        force = Some(open);
                    }
                }
            }
            // Right-to-left, so these are added in reverse of how they read.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let patch = icon_button(ui, "\u{f0c5}", true).on_hover_text("Patch");
                egui::Popup::menu(&patch).show(|ui| {
                    if ui.add_enabled(has_tracked, egui::Button::new("Create Patch from Changes…")).clicked() {
                        ui.close();
                        if let Some(dest) = super::patch::save_patch("changes.patch") {
                            actions.push(Action::Op(Op::CreatePatchFromChanges { staged_only: false, dest }));
                        }
                    }
                    if ui.add_enabled(has_staged, egui::Button::new("Create Patch from Staged…")).clicked() {
                        ui.close();
                        if let Some(dest) = super::patch::save_patch("staged.patch") {
                            actions.push(Action::Op(Op::CreatePatchFromChanges { staged_only: true, dest }));
                        }
                    }
                    ui.separator();
                    if ui.add_enabled(!busy, egui::Button::new("Apply Patch…")).clicked() {
                        ui.close();
                        if let Some(d) = super::patch::apply_patch_dialog() {
                            actions.push(Action::Dialog(d));
                        }
                    }
                });
                // Target: the clicked file if any, otherwise every checked (staged) file.
                let clicked: Option<StatusEntry> = selection
                    .as_ref()
                    .and_then(|(_, path)| view.status.iter().find(|e| &e.path == path).cloned());
                let targets: Vec<StatusEntry> = match clicked {
                    Some(e) => vec![e],
                    None => staged.clone(),
                };
                let hover = match targets.as_slice() {
                    [] => "Nothing to roll back".to_string(),
                    [e] if e.is_untracked() => format!("Delete untracked '{}' from disk", e.path),
                    [e] => format!("Discard all changes to '{}' and restore from HEAD", e.path),
                    many => format!("Discard all changes to {} checked files and restore from HEAD", many.len()),
                };
                let rollback = icon_button(ui, "\u{f0e2}", !busy && !targets.is_empty());
                if rollback.on_hover_text(hover).clicked() {
                    actions.push(Action::Dialog(rollback_dialog(&targets)));
                }
                let staged_paths: Vec<String> = staged.iter().map(|e| e.path.clone()).collect();
                let unstage_all = icon_button(ui, "\u{f066}", !busy && !staged_paths.is_empty());
                if unstage_all.on_hover_text("Unstage All").clicked() {
                    actions.push(Action::Op(Op::Unstage(staged_paths)));
                }
                if icon_button(ui, "\u{f00c}", !busy).on_hover_text("Stage All").clicked() {
                    actions.push(Action::Op(Op::StageAll));
                }
            });
        });
        // Changes may have switched the tree setting above.
        if tree != settings.commit_files_tree {
            settings.commit_files_tree = tree;
            settings.save();
        }
        ui.add_space(4.0);

        // ---- file filter, full width
        let resp = ui
            .scope(|ui| {
                let w = &mut ui.visuals_mut().widgets;
                for st in [&mut w.inactive, &mut w.hovered] {
                    st.corner_radius = egui::CornerRadius::same(6);
                    st.bg_stroke = egui::Stroke::new(1.0, v("input-border"));
                }
                w.active.corner_radius = egui::CornerRadius::same(6);
                ui.visuals_mut().extreme_bg_color = v("input-bg");
                ui.add(
                    egui::TextEdit::singleline(&mut filter)
                        .hint_text("Filter files\u{2026}")
                        .font(egui::FontId::proportional(12.0))
                        .margin(egui::Margin { left: 30, right: 8, top: 6, bottom: 6 })
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        ui.painter().text(
            resp.rect.left_center() + egui::vec2(15.0, 0.0),
            egui::Align2::CENTER_CENTER,
            "\u{f002}",
            egui::FontId::proportional(11.0),
            muted,
        );
        ui.add_space(2.0);

        // ---- file sections
        let q = filter.trim().to_lowercase();
        let keep = |list: &[StatusEntry]| -> Vec<StatusEntry> {
            list.iter().filter(|e| q.is_empty() || e.path.to_lowercase().contains(&q)).cloned().collect()
        };
        egui::ScrollArea::vertical()
            .id_salt("status_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !conflicts.is_empty() {
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Merge Conflicts ({})", conflicts.len())).color(crate::theme::sys::orange(dark)),
                    )
                    .id_salt("st_conflicts")
                    .default_open(true)
                    .show(ui, |ui| {
                        if ui.button("Resolve\u{2026}").clicked() {
                            actions.push(Action::Resolve);
                        }
                        for e in &conflicts {
                            let sel = selection.as_ref() == Some(&(false, e.path.clone()));
                            ui.horizontal_wrapped(|ui| {
                                if file_label(ui, git_core::log::ChangeKind::Unmerged, &e.path, sel).clicked() {
                                    actions.push(Action::Diff(e.clone(), false));
                                }
                                ui.weak(e.conflict_description());
                            });
                        }
                    });
                }
                section(ui, "Staged Changes", "st_staged", &keep(&staged), true, tree, force, &root, &selection, &mut actions);
                section(ui, "Changes", "st_unstaged", &keep(&unstaged), false, tree, force, &root, &selection, &mut actions);
                section(ui, "Unversioned Files", "st_untracked", &keep(&untracked), false, tree, force, &root, &selection, &mut actions);
                if view.status.is_empty() {
                    ui.weak("Nothing to commit, working tree clean");
                }
            });
    });
    ui.data_mut(|d| d.insert_temp(fid, filter));

    for a in actions {
        match a {
            Action::Op(op) => view.run(op),
            Action::Dialog(d) => view.dialog = Some(d),
            Action::Diff(e, staged) => view.open_status_diff(&e, staged),
            Action::Edit(path) => view.open_in_editor(&path),
            Action::Compare(e, staged) => view.open_compare_dialog_for(&e, staged),
            Action::Resolve => view.open_conflicts(),
            Action::Amend(on) => {
                view.amend = on;
                if on && view.commit_message.trim().is_empty() {
                    view.jobs.load_last_message();
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn section(
    ui: &mut egui::Ui,
    title: &str,
    id: &str,
    entries: &[StatusEntry],
    staged: bool,
    tree: bool,
    force: Option<bool>,
    repo_root: &str,
    selection: &Option<(bool, String)>,
    actions: &mut Vec<Action>,
) {
    if entries.is_empty() {
        return;
    }
    let dark = ui.visuals().dark_mode;
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(id), true);
    state
        .show_header(ui, |ui| {
            ui.label(RichText::new(title).size(13.0).color(crate::theme::var(dark, "text-primary")));
            count_badge(ui, &entries.len().to_string());
        })
        .body(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if tree {
                let mut nodes = Node::default();
                for e in entries {
                    nodes.insert(e);
                }
                nodes.compact();
                if let Some(open) = force {
                    nodes.set_open_all(ui.ctx(), id, "", open);
                }
                tree_rows(ui, &nodes, id, "", staged, repo_root, selection, actions);
            } else {
                for e in entries {
                    file_row(ui, e, staged, repo_root, selection, true, actions);
                }
            }
        });
}

/// One changed file: stage checkbox, status letter + name (+ dimmed dir), click → diff, context menu.
fn file_row(ui: &mut egui::Ui, e: &StatusEntry, staged: bool, repo_root: &str, selection: &Option<(bool, String)>, show_dir: bool, actions: &mut Vec<Action>) {
    let dark = ui.visuals().dark_mode;
    let code = if staged { e.index } else { e.worktree };
    let sel = selection.as_ref() == Some(&(staged, e.path.clone()));
    let row = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let mut checked = staged;
            let hover = if staged { "Unstage" } else { "Stage" };
            if ui.checkbox(&mut checked, "").on_hover_text(hover).changed() {
                let paths = vec![e.path.clone()];
                actions.push(Action::Op(if staged { Op::Unstage(paths) } else { Op::Stage(paths) }));
            }
            let r = file_label_ex(ui, status_kind(code), &e.path, sel, show_dir);
            let r = match &e.orig_path {
                Some(o) => r.on_hover_text(format!("{o} \u{2192} {}", e.path)),
                None => r,
            };
            if r.clicked() {
                actions.push(Action::Diff(e.clone(), staged));
            }
            r.context_menu(|ui| entry_menu(ui, e, staged, repo_root, actions));
        });
    });
    let rr = row.response.rect;
    ui.painter().hline(rr.x_range(), rr.bottom(), egui::Stroke::new(1.0, crate::theme::var(dark, "border")));
}

/// Directory tree of changed files; single-child directory chains are merged into one row (`a/b/c`).
#[derive(Default)]
struct Node<'a> {
    dirs: BTreeMap<String, Node<'a>>,
    files: Vec<&'a StatusEntry>,
}

impl<'a> Node<'a> {
    fn insert(&mut self, e: &'a StatusEntry) {
        let mut node = self;
        let mut parts: Vec<&str> = e.path.split('/').collect();
        parts.pop();
        for p in parts {
            node = node.dirs.entry(p.to_string()).or_default();
        }
        node.files.push(e);
    }

    fn compact(&mut self) {
        let dirs = std::mem::take(&mut self.dirs);
        for (mut name, mut child) in dirs {
            while child.files.is_empty() && child.dirs.len() == 1 {
                let (sub, grand) = child.dirs.pop_first().expect("one dir");
                name = format!("{name}/{sub}");
                child = grand;
            }
            child.compact();
            self.dirs.insert(name, child);
        }
    }

    /// Opens or closes every folder below this node, including ones hidden inside collapsed parents.
    fn set_open_all(&self, ctx: &egui::Context, id: &str, prefix: &str, open: bool) {
        for (name, child) in &self.dirs {
            let full = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, dir_id(id, &full), true);
            state.set_open(open);
            state.store(ctx);
            child.set_open_all(ctx, id, &full, open);
        }
    }

    fn paths(&self, out: &mut Vec<String>) {
        for d in self.dirs.values() {
            d.paths(out);
        }
        out.extend(self.files.iter().map(|e| e.path.clone()));
    }
}

/// Stable id of a tree folder's open state (independent of nesting, so it can be set from outside).
fn dir_id(section: &str, dir: &str) -> egui::Id {
    egui::Id::unique(("commit_tree_dir", section, dir))
}

#[allow(clippy::too_many_arguments)]
fn tree_rows(
    ui: &mut egui::Ui,
    node: &Node,
    id: &str,
    prefix: &str,
    staged: bool,
    repo_root: &str,
    selection: &Option<(bool, String)>,
    actions: &mut Vec<Action>,
) {
    let dark = ui.visuals().dark_mode;
    for (name, child) in &node.dirs {
        let full = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let mut paths = Vec::new();
        child.paths(&mut paths);
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), dir_id(id, &full), true);
        state
            .show_header(ui, |ui| {
                let mut checked = staged;
                let hover = if staged { "Unstage all in folder" } else { "Stage all in folder" };
                if ui.checkbox(&mut checked, "").on_hover_text(hover).changed() {
                    actions.push(Action::Op(if staged { Op::Unstage(paths.clone()) } else { Op::Stage(paths.clone()) }));
                }
                let muted = crate::theme::var(dark, "text-muted");
                ui.label(RichText::new("\u{f07b}").size(11.0).color(muted));
                // A long path must not hold the panel wide; keep room for the count.
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - 32.0).max(20.0));
                    let text = RichText::new(name).color(crate::theme::var(dark, "text-primary"));
                    ui.add(egui::Label::new(text).truncate());
                });
                ui.label(RichText::new(paths.len().to_string()).size(11.0).color(muted));
            })
            .body(|ui| tree_rows(ui, child, id, &full, staged, repo_root, selection, actions));
    }
    for e in &node.files {
        file_row(ui, e, staged, repo_root, selection, false, actions);
    }
}

/// Collapsible panel title row: chevron + title on the left, `right` drawn right-to-left on the right.
/// A count in a rounded bubble. Tinted from the text color, so it shows in every theme.
fn count_badge(ui: &mut egui::Ui, text: &str) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(ui.visuals().text_color().gamma_multiply(0.1))
        .corner_radius(9.0)
        .inner_margin(egui::Margin::symmetric(7, 1))
        .show(ui, |ui| {
            let text = RichText::new(text).size(11.0).color(crate::theme::var(dark, "text-secondary"));
            ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend));
        });
}

/// Collapsible panel title row: chevron, title and a count. Returns true when clicked.
fn panel_header(ui: &mut egui::Ui, title: &str, collapsed: bool, note: &str) -> bool {
    let dark = ui.visuals().dark_mode;
    let mut clicked = false;
    ui.horizontal(|ui| {
        let chevron = if collapsed { "\u{25b6}" } else { "\u{25bc}" };
        let mut job = egui::text::LayoutJob::default();
        let fmt = |size: f32, color| {
            let mut f = egui::TextFormat::simple(egui::FontId::proportional(size), color);
            f.valign = egui::Align::Center;
            f
        };
        job.append(&format!("{chevron}  "), 0.0, fmt(9.0, ui.visuals().weak_text_color()));
        job.append(title, 0.0, fmt(13.0, crate::theme::var(dark, "text-primary")));
        clicked = ui.add(egui::Button::new(job).frame(false)).clicked();
        count_badge(ui, note);
    });
    clicked
}

/// Borderless toolbar icon; the frame only shows on hover or press.
fn icon_button(ui: &mut egui::Ui, glyph: &str, enabled: bool) -> egui::Response {
    let color = crate::theme::var(ui.visuals().dark_mode, "text-primary");
    let button = egui::Button::new(RichText::new(glyph).size(12.0).color(color))
        .wrap_mode(egui::TextWrapMode::Extend)
        .frame_when_inactive(false)
        .corner_radius(4.0)
        .min_size(egui::vec2(26.0, 24.0));
    ui.add_enabled(enabled, button)
}

#[derive(Clone, Copy, PartialEq)]
pub enum BtnKind {
    Normal,
    Primary,
    Danger,
}

/// Rounded dialog-style button: optional leading icon glyph, normal / teal primary / red danger.
pub fn design_button(ui: &mut egui::Ui, icon: &str, label: &str, kind: BtnKind, enabled: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let v = |k: &str| crate::theme::var(dark, k);
    let (fill, stroke, text) = match kind {
        BtnKind::Normal => (v("ctrl-bg"), v("ctrl-border"), v("ctrl-text")),
        BtnKind::Primary => (crate::theme::sys::teal(dark), crate::theme::sys::teal(dark), v("content-bg")),
        BtnKind::Danger => (crate::theme::sys::red(dark).gamma_multiply(0.12), crate::theme::sys::red(dark).gamma_multiply(0.7), crate::theme::sys::red(dark)),
    };
    let mut job = egui::text::LayoutJob::default();
    let fmt = |size: f32| {
        let mut f = egui::TextFormat::simple(egui::FontId::proportional(size), text);
        f.valign = egui::Align::Center;
        f
    };
    if !icon.is_empty() {
        job.append(icon, 0.0, fmt(11.0));
        if !label.is_empty() {
            job.append("  ", 0.0, fmt(12.0));
        }
    }
    job.append(label, 0.0, fmt(12.5));
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
        ui.add_enabled(
            enabled,
            egui::Button::new(job).wrap_mode(egui::TextWrapMode::Extend).fill(fill).stroke(egui::Stroke::new(1.0, stroke)).corner_radius(6.0).min_size(egui::vec2(0.0, 28.0)),
        )
    })
    .inner
}

fn entry_menu(ui: &mut egui::Ui, e: &StatusEntry, staged: bool, repo_root: &str, actions: &mut Vec<Action>) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let paths = vec![e.path.clone()];
    if ui.button("Show Diff").clicked() {
        actions.push(Action::Diff(e.clone(), staged));
        ui.close();
    }
    let on_disk = std::path::Path::new(repo_root).join(&e.path).is_file();
    if ui.add_enabled(on_disk, egui::Button::new("Open in Editor")).clicked() {
        actions.push(Action::Edit(e.path.clone()));
        ui.close();
    }
    if ui.button("Compare with Other Commit…").clicked() {
        actions.push(Action::Compare(e.clone(), staged));
        ui.close();
    }
    if staged {
        if ui.button("Unstage").clicked() {
            actions.push(Action::Op(Op::Unstage(paths.clone())));
            ui.close();
        }
    } else if ui.button("Stage").clicked() {
        actions.push(Action::Op(Op::Stage(paths.clone())));
        ui.close();
    }
    ui.separator();
    let label = if e.is_untracked() { "Delete File…" } else { "Rollback…" };
    if ui.button(label).clicked() {
        actions.push(Action::Dialog(rollback_dialog(std::slice::from_ref(e))));
        ui.close();
    }
    if ui.button("Copy Path").clicked() {
        ui.ctx().copy_text(e.path.clone());
        ui.close();
    }
}

/// Confirmation dialog for discarding files: deletes untracked files, rolls back tracked ones.
fn rollback_dialog(entries: &[StatusEntry]) -> Dialog {
    let paths: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
    if let [e] = entries {
        if e.is_untracked() {
            return dialogs::confirm(
                "Delete File",
                format!("Delete untracked '{}' from disk? It cannot be recovered with git.", e.path),
                Op::DeleteUntracked(paths),
                true,
            )
            .expect("dialog");
        }
    }
    let what = match entries {
        [e] => format!("'{}'", e.path),
        _ => format!("{} files", entries.len()),
    };
    dialogs::confirm(
        "Rollback Changes",
        format!("Discard all changes to {what} (staged and unstaged) and restore from HEAD?"),
        Op::Rollback(paths),
        true,
    )
    .expect("dialog")
}
