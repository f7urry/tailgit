//! Unified title bar in three zones:
//! Context (repository switcher + pull · push · fetch) / View (Workspace · Commits · Changes) /
//! Branch (branch pill, quick-create "+", settings).

use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::widgets::{ctrl_group, group_button, group_divider, segmented, square_button};
use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::settings::Settings;
use crate::theme::sys;
use crate::ui::{self, dialogs::Dialog};

/// Toolbar buttons collapse to icons below this window width.
const COMPACT_WIDTH: f32 = 1100.0;

pub(super) fn show(
    ui: &mut egui::Ui,
    view: &mut RepoView,
    settings: &mut Settings,
    show_sidebar: bool,
    show_settings: &mut bool,
    open_request: &mut Option<PathBuf>,
) {
    let dark = ui.visuals().dark_mode;
    shortcuts(ui, view);
    let sidebar_visible = show_sidebar && view_has_sidebar(ui);
    let frame = egui::Frame::new().fill(crate::theme::var(dark, "toolbar-bg")).inner_margin(egui::Margin::symmetric(16, 0));
    egui::Panel::top("toolbar").frame(frame).exact_size(48.0).show_separator_line(false).show(ui, |ui| {
        let bar = ui.max_rect();
        let drag = ui.interact(bar, egui::Id::unique("titlebar_drag"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        // Bottom hairline separating the toolbar from the content.
        ui.painter().hline(bar.x_range().expand(16.0), bar.bottom() - 0.5, egui::Stroke::new(1.0, crate::theme::var(dark, "toolbar-border")));
        let compact = ui.ctx().content_rect().width() < COMPACT_WIDTH;
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 48.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let row = ui.max_rect();
            ui.spacing_mut().item_spacing.x = 6.0;

            // Zone 1: context. The repository switcher lives in the sidebar header when it is shown.
            if !sidebar_visible {
                ui.add_space(68.0);
                repo_switcher(ui, view, settings, open_request);
                ui.label(RichText::new("/").weak());
            }
            sync_cluster(ui, view, settings, compact);

            // Zone 2: view switcher, centered on the bar.
            view_switcher(ui, view, row);

            // Zone 3: branch, create, settings.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if square_button(ui, "\u{f013}", 14.0, false).on_hover_text("Settings (\u{2318},)").clicked() {
                    *show_settings = true;
                }
                quick_create(ui, view);
                branch_pill(ui, view);
            });
        });
        ui.add_space(7.0);
    });
}

/// Whether the full-height sidebar panel was laid out this frame (it hosts the repository switcher).
fn view_has_sidebar(ui: &egui::Ui) -> bool {
    ui.ctx().content_rect().left() < ui.available_rect_before_wrap().left() - 1.0
}

/// Global shortcuts owned by the toolbar.
fn shortcuts(ui: &mut egui::Ui, view: &mut RepoView) {
    for (key, tab) in [(egui::Key::Num1, Tab::Folder), (egui::Key::Num2, Tab::Log), (egui::Key::Num3, Tab::Commit)] {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
            ui::switch_tab(view, tab);
        }
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num4)) {
        ui.ctx().data_mut(|d| d.insert_temp(ui::stash_sidebar::reveal_id(), true));
    }
    let busy = view.busy.is_some();
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) && view.dialog.is_none() {
        view.dialog = Some(new_branch_dialog(view));
    }
    let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    if ui.input_mut(|i| i.consume_key(cmd_shift, egui::Key::S)) && view.dialog.is_none() && !busy {
        view.dialog = Some(stash_dialog());
    }
}

fn new_branch_dialog(view: &RepoView) -> Dialog {
    let head = view
        .log
        .data
        .as_ref()
        .and_then(|d| d.refs.head.branch_name().map(str::to_string))
        .unwrap_or_else(|| "HEAD".into());
    Dialog::NewBranch { start: "HEAD".into(), start_label: head, name: String::new(), checkout: true }
}

fn stash_dialog() -> Dialog {
    Dialog::Stash { message: String::new(), untracked: false, keep_index: false }
}

/// Folder icon + repository name; the popover lists recent repositories.
pub(super) fn repo_switcher(ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings, open_request: &mut Option<PathBuf>) {
    let weak = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::default();
    job.append("\u{f07b}  ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.5), weak));
    let name: String = if view.name.chars().count() > 28 { format!("{}…", view.name.chars().take(27).collect::<String>()) } else { view.name.clone() };
    job.append(&name, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.5), crate::theme::var(ui.visuals().dark_mode, "text-primary")));
    job.append("  \u{f078}", 0.0, egui::TextFormat::simple(egui::FontId::proportional(8.5), weak));
    let resp = ui
        .add(egui::Button::new(job).frame_when_inactive(false).corner_radius(6.0).min_size(egui::vec2(0.0, 26.0)))
        .on_hover_text(format!("{}\nSwitch repository", view.root));
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_width(260.0);
        ui.label(ui::branch_tree::section_title(ui, "Recent repositories", settings.recent.len()));
        ui.add_space(2.0);
        let mut remove: Option<String> = None;
        for root in settings.recent.clone().iter().take(settings.recent_limit) {
            let path = std::path::Path::new(root);
            let short = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.clone());
            let current = *root == view.root;
            let mut job = egui::text::LayoutJob::default();
            let strong = ui.visuals().strong_text_color();
            job.append(&short, 0.0, egui::TextFormat::simple(egui::FontId::proportional(13.0), strong));
            if current {
                job.append("  \u{f00c}", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), sys::blue(ui.visuals().dark_mode)));
            }
            let full = tilde(root);
            let n = full.chars().count();
            let shown = if n > 32 { format!("…{}", full.chars().skip(n - 31).collect::<String>()) } else { full };
            job.append(&format!("\n{shown}"), 0.0, egui::TextFormat::simple(egui::FontId::monospace(10.5), ui.visuals().weak_text_color()));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let x_w = 26.0;
                let w = ui.available_width() - x_w - 2.0;
                if ui.add(egui::Button::selectable(current, (job, egui::Atom::grow())).min_size(egui::vec2(w, 0.0))).clicked() {
                    if !current {
                        *open_request = Some(PathBuf::from(root));
                    }
                    ui.close();
                }
                if ui
                    .add_sized([x_w, 36.0], egui::Button::new("\u{f00d}").frame(false))
                    .on_hover_text("Remove from recent")
                    .clicked()
                {
                    remove = Some(root.clone());
                }
            });
        }
        if let Some(r) = remove {
            settings.remove_recent(&r);
        }
        ui.separator();
        if !settings.recent.is_empty() && ui.button("\u{f1f8}  Clear All History").clicked() {
            settings.clear_recent();
        }
        if ui.button("\u{f067}  Open Local Repository\u{2026}").clicked() {
            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                *open_request = Some(p);
            }
            ui.close();
        }
    });
}

/// `/Users/me/x` → `~/x`.
fn tilde(path: &str) -> String {
    match directories::UserDirs::new().map(|d| d.home_dir().display().to_string()) {
        Some(home) if path.starts_with(&home) => format!("~{}", &path[home.len()..]),
        _ => path.to_string(),
    }
}

/// Current branch pill; the popover filters and checks out local branches.
fn branch_pill(ui: &mut egui::Ui, view: &mut RepoView) {
    let dark = ui.visuals().dark_mode;
    let Some(data) = view.log.data.as_ref() else { return };
    let label = match &data.refs.head {
        git_core::refs::Head::Detached { hash } => format!("detached {}", &hash[..8.min(hash.len())]),
        h => h.branch_name().unwrap_or("HEAD").to_string(),
    };
    let mut job = egui::text::LayoutJob::default();
    job.append("\u{f126}  ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.5), sys::green(dark)));
    job.append(&label, 0.0, egui::TextFormat::simple(egui::FontId::monospace(11.5), crate::theme::var(dark, "ctrl-text")));
    job.append("   \u{f078}", 0.0, egui::TextFormat::simple(egui::FontId::proportional(8.0), crate::theme::var(dark, "text-muted")));
    let ctrl = |key| crate::theme::var(dark, key);
    let resp = ui
        .scope(|ui| {
            ui.visuals_mut().widgets.hovered.weak_bg_fill = ctrl("ctrl-hover");
            ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ctrl("ctrl-border"));
            ui.visuals_mut().widgets.active.weak_bg_fill = ctrl("ctrl-press");
            ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
            ui.add(
                egui::Button::new(job)
                    .fill(ctrl("ctrl-bg"))
                    .stroke(egui::Stroke::new(1.0, ctrl("ctrl-border")))
                    .corner_radius(6.0)
                    .min_size(egui::vec2(0.0, 26.0)),
            )
        })
        .inner
        .on_hover_text("Switch branch");
    let branches: Vec<(String, bool)> = data.refs.local.iter().map(|b| (b.name.clone(), b.is_current)).collect();
    let filter_id = egui::Id::unique("branch_pill_filter");
    let mut op: Option<Op> = None;
    let mut dialog: Option<Dialog> = None;
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(250.0);
        let mut filter: String = ui.ctx().data(|d| d.get_temp(filter_id)).unwrap_or_default();
        let field = ui
            .scope(|ui| {
                let v = ui.visuals_mut();
                for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                    w.corner_radius = egui::CornerRadius::same(8);
                }
                let border = egui::Stroke::new(1.0, ctrl("input-border"));
                v.widgets.inactive.bg_stroke = border;
                v.widgets.hovered.bg_stroke = border;
                v.selection.stroke = egui::Stroke::new(1.0, ctrl("accent"));
                // Explicit margin: the menu style's tight button padding would otherwise apply.
                ui.add(
                    egui::TextEdit::singleline(&mut filter)
                        .hint_text("Filter branches")
                        .font(egui::FontId::proportional(12.0))
                        .margin(egui::Margin { left: 30, right: 8, top: 4, bottom: 4 })
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        ui.painter().text(
            field.rect.left_center() + egui::vec2(15.0, 0.0),
            egui::Align2::CENTER_CENTER,
            "\u{f002}",
            egui::FontId::proportional(11.5),
            ctrl("text-muted"),
        );
        if !field.has_focus() && filter.is_empty() {
            field.request_focus();
        }
        ui.ctx().data_mut(|d| d.insert_temp(filter_id, filter.clone()));
        ui.add_space(2.0);
        ui.label(ui::branch_tree::section_title(ui, "Switch branch", branches.len()));
        let needle = filter.trim().to_lowercase();
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (name, current) in branches.iter().filter(|(n, _)| n.to_lowercase().contains(&needle)) {
                let mut job = egui::text::LayoutJob::default();
                job.append(name, 0.0, egui::TextFormat::simple(egui::FontId::monospace(12.0), ui.visuals().text_color()));
                if name == "main" || name == "master" {
                    job.append("  default", 0.0, egui::TextFormat::simple(egui::FontId::proportional(10.5), sys::green(dark)));
                }
                let r = ui.add(egui::Button::selectable(*current, job).min_size(egui::vec2(ui.available_width(), 0.0)));
                if r.clicked() && !*current {
                    op = Some(Op::Checkout(name.clone()));
                    ui.close();
                }
                r.context_menu(|ui| {
                    if ui.button("Rename\u{2026}").clicked() {
                        dialog = Some(Dialog::RenameBranch { old: name.clone(), name: name.clone() });
                        ui.close();
                    }
                    if ui.add_enabled(!*current, egui::Button::new("Delete\u{2026}")).clicked() {
                        dialog = Some(Dialog::Confirm {
                            title: "Delete Branch".into(),
                            text: format!("Delete local branch '{name}'? Unmerged commits are refused unless you force-delete."),
                            op: Op::DeleteBranch { name: name.clone(), force: false },
                            danger: true,
                            ok: "OK".into(),
                        });
                        ui.close();
                    }
                });
            }
        });
        ui.separator();
        if ui.button(RichText::new("\u{f067}  Create New Branch\u{2026}").color(sys::blue(dark))).clicked() {
            dialog = Some(Dialog::NewBranch { start: "HEAD".into(), start_label: label.clone(), name: String::new(), checkout: true });
            ui.close();
        }
    });
    if !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp)) {
        ui.ctx().data_mut(|d| d.remove::<String>(filter_id));
    }
    if let Some(d) = dialog {
        view.dialog = Some(d);
    }
    if let Some(o) = op {
        view.run(o);
    }
}

/// Text-only segmented control centered on the title bar.
fn view_switcher(ui: &mut egui::Ui, view: &mut RepoView, row: egui::Rect) {
    let changes = view.change_count();
    let tabs = [(Tab::Folder, "Workspace", 0, "\u{2318}1"), (Tab::Log, "Commits", 0, "\u{2318}2"), (Tab::Commit, "Changes", changes, "\u{2318}3")];
    let items: Vec<(&str, usize, bool, &str)> = tabs.iter().map(|(t, l, n, k)| (*l, *n, view.tab == *t, *k)).collect();
    if let Some(i) = segmented(ui, row.center().x, row.center().y, &items) {
        ui::switch_tab(view, tabs[i].0);
    }
}

/// Pull / Push / Fetch in one pill, with incoming and outgoing counts.
fn sync_cluster(ui: &mut egui::Ui, view: &mut RepoView, settings: &Settings, compact: bool) {
    let dark = ui.visuals().dark_mode;
    let busy = view.busy.is_some();
    let (ahead, behind, upstream) = view
        .log
        .data
        .as_ref()
        .and_then(|d| d.refs.current_branch())
        .map(|b| (b.ahead, b.behind, b.upstream.clone()))
        .unwrap_or((0, 0, None));
    let up = upstream.unwrap_or_else(|| "upstream".into());
    // Left-to-right layout: Pull, Push, Fetch.
    ctrl_group(ui, |ui| {
        let pull = group_button(ui, "\u{2193}", if compact { "" } else { "Pull" }, behind as usize, crate::theme::var(dark, "sky"), !busy)
            .on_hover_text(format!("Pull {behind} incoming commit{} from {up}", if behind == 1 { "" } else { "s" }));
        group_divider(ui);
        let push = group_button(ui, "\u{2191}", if compact { "" } else { "Push" }, ahead as usize, crate::theme::var(dark, "emerald"), !busy)
            .on_hover_text(format!("Push {ahead} outgoing commit{} to {up}", if ahead == 1 { "" } else { "s" }));
        group_divider(ui);
        let fetch = if busy {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(if compact { 34.0 } else { 64.0 }, 24.0), egui::Sense::hover());
            egui::Spinner::new().size(13.0).paint_at(ui, egui::Rect::from_center_size(r.center(), egui::vec2(13.0, 13.0)));
            resp.on_hover_text(format!("{}\n{}", view.busy.clone().unwrap_or_default(), view.progress))
        } else {
            let secondary = crate::theme::var(dark, "text-secondary");
            group_button(ui, "\u{f021}", if compact { "" } else { "Fetch" }, 0, secondary, true).on_hover_text("Fetch remote refs")
        };
        if fetch.clicked() && !busy {
            view.run(Op::Fetch);
        }
        if push.clicked() {
            ui::request_push(view);
        }
        let modes = settings.pull_modes();
        if let [(_, mode)] = modes[..] {
            // A single enabled strategy is the default: Pull runs it directly.
            if pull.clicked() && !busy {
                view.run(Op::Pull(mode));
            }
        } else {
            egui::Popup::menu(&pull).show(|ui| {
                for (label, mode) in modes {
                    if ui.button(format!("Pull ({label})")).clicked() {
                        view.run(Op::Pull(mode));
                        ui.close();
                    }
                }
            });
        }
    });
}

/// "+" button: New Branch / Stash Changes.
fn quick_create(ui: &mut egui::Ui, view: &mut RepoView) {
    let busy = view.busy.is_some();
    let r = square_button(ui, "+", 16.0, true).on_hover_text("Create branch or stash changes");
    egui::Popup::menu(&r).show(|ui| {
        ui.set_min_width(200.0);
        let dark = ui.visuals().dark_mode;
        let text_c = ui.visuals().text_color();
        let item = |icon: &str, c: egui::Color32, text: &str| {
            let mut job = egui::text::LayoutJob::default();
            job.append(&format!("{icon}  "), 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.0), c));
            job.append(text, 0.0, egui::TextFormat::simple(egui::FontId::proportional(13.0), text_c));
            job
        };
        if ui.add(egui::Button::new(item("\u{f126}", sys::green(dark), "New Branch\u{2026}")).shortcut_text("\u{2318}B")).clicked() {
            view.dialog = Some(new_branch_dialog(view));
            ui.close();
        }
        if ui
            .add_enabled(!busy, egui::Button::new(item("\u{f187}", sys::orange(dark), "Stash Changes\u{2026}")).shortcut_text("\u{2318}\u{21e7}S"))
            .clicked()
        {
            view.dialog = Some(stash_dialog());
            ui.close();
        }
        ui.separator();
        let normal = view.state == git_core::repo_state::RepoState::Normal;
        if ui.add_enabled(!busy && normal, egui::Button::new(item("\u{f0c5}", sys::blue(dark), "Apply Patch\u{2026}"))).clicked() {
            ui.close();
            if let Some(d) = ui::patch::apply_patch_dialog() {
                view.dialog = Some(d);
            }
        }
        if ui.add_enabled(!busy, egui::Button::new(item("\u{f187}", sys::blue(dark), "Apply Bundle\u{2026}"))).clicked() {
            ui.close();
            match ui::patch::apply_bundle_dialog(&view.jobs.git) {
                Ok(Some(d)) => view.dialog = Some(d),
                Ok(None) => {}
                Err(e) => view.notify(false, e),
            }
        }
    });
}
