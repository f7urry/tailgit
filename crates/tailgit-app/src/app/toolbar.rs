//! Title bar + toolbar: two button pills (git actions, views/open/settings).

use std::path::PathBuf;

use eframe::egui;

use super::widgets::{bar_button, group_frame};
use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::settings::Settings;
use crate::ui::{self, dialogs::Dialog};
use git_core::ops::PullMode;

pub(super) fn show(
    ui: &mut egui::Ui,
    view: &mut RepoView,
    _settings: &mut Settings,
    show_sidebar: bool,
    show_settings: &mut bool,
    _open_request: &mut Option<PathBuf>,
) {
    let dark = ui.visuals().dark_mode;
    egui::Panel::top("toolbar").frame(crate::theme::chrome(dark)).show_separator_line(false).show(ui, |ui| {
        let bar = ui.max_rect();
        let drag = ui.interact(bar, egui::Id::unique("titlebar_drag"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        ui.add_space(6.0);
        let busy = view.busy.is_some();
        let (ahead, behind) = view
            .log
            .data
            .as_ref()
            .and_then(|d| d.refs.current_branch())
            .map(|b| (b.ahead, b.behind))
            .unwrap_or((0, 0));
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 38.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(if show_sidebar { 4.0 } else { 84.0 });
            ui.spacing_mut().item_spacing.x = 8.0;
            let dark = ui.visuals().dark_mode;

            let changes = view.change_count();
            let stashes = view.stashes.len();
            let before = view.tab;
            for (key, tab) in [
                (egui::Key::Num1, Tab::Folder),
                (egui::Key::Num2, Tab::Log),
                (egui::Key::Num3, Tab::Commit),
                (egui::Key::Num4, Tab::Stash),
            ] {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    view.tab = tab;
                }
            }
            let cur = view.tab;
            let target = {
                let sel = view.log.inputs.branch.as_deref().filter(|b| *b != "HEAD");
                view.log.data.as_ref().and_then(|d| {
                    sel.and_then(|n| d.refs.find_local(n)).or_else(|| d.refs.current_branch()).map(|b| (b.name.clone(), b.is_current))
                })
            };
            let (fetch_r, pull_r, push_r, stash_r, branch_r, rename_r, drop_r) = group_frame(ui, dark, |ui| {
                let pull_label = if behind > 0 { format!("Pull {behind}") } else { "Pull".to_string() };
                let push_label = if ahead > 0 { format!("Push {ahead}") } else { "Push".to_string() };
                (
                    bar_button(ui, "\u{f381}", "Fetch", false, !busy),
                    bar_button(ui, "\u{f0ab}", &pull_label, false, !busy),
                    bar_button(ui, "\u{f0aa}", &push_label, false, !busy),
                    bar_button(ui, "\u{f187}", "Stash", false, !busy),
                    bar_button(ui, "\u{f067}", "Branch", false, !busy),
                    bar_button(ui, "\u{f044}", "Rename", false, !busy && target.is_some())
                        .on_hover_text("Rename the branch selected in the log filter (default: current)"),
                    bar_button(ui, "\u{f1f8}", "Drop", false, !busy && target.as_ref().is_some_and(|t| !t.1))
                        .on_hover_text("Delete the branch selected in the log filter (the current branch can't be deleted)"),
                )
            });
            if branch_r.clicked() {
                let head = view.log.data.as_ref().and_then(|d| d.refs.head.branch_name().map(str::to_string)).unwrap_or_else(|| "HEAD".into());
                view.dialog = Some(Dialog::NewBranch {
                    start: "HEAD".into(),
                    start_label: head,
                    name: String::new(),
                    checkout: true,
                });
            }
            if let Some((name, _)) = &target {
                if rename_r.clicked() {
                    view.dialog = Some(Dialog::RenameBranch { old: name.clone(), name: name.clone() });
                }
                if drop_r.clicked() {
                    view.dialog = Some(Dialog::Confirm {
                        title: "Delete Branch".into(),
                        text: format!("Delete local branch '{name}'? Unmerged commits are refused unless you force-delete."),
                        op: Op::DeleteBranch { name: name.clone(), force: false },
                        danger: true,
                        ok: "OK".into(),
                    });
                }
            }
            if fetch_r.clicked() {
                view.run(Op::Fetch);
            }
            egui::Popup::menu(&pull_r).show(|ui| {
                for (label, mode) in [
                    ("Pull (merge)", PullMode::Merge),
                    ("Pull (rebase)", PullMode::Rebase),
                    ("Pull (fast-forward only)", PullMode::FastForwardOnly),
                ] {
                    if ui.button(label).clicked() {
                        view.run(Op::Pull(mode));
                        ui.close();
                    }
                }
            });
            if push_r.clicked() {
                match ui::dialogs::push_dialog(view) {
                    Some(d) => view.dialog = Some(d),
                    None => view.notify(false, "Nothing to push: no current branch or no remotes".into()),
                }
            }
            if stash_r.clicked() {
                view.dialog = Some(Dialog::Stash {
                    message: String::new(),
                    untracked: false,
                    keep_index: false,
                });
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                ui.add_space(6.0);
                let (set_r, st, lc, ac, folder_r) = group_frame(ui, dark, |ui| {
                    let lc_label = if changes > 0 { format!("Changes {changes}") } else { "Changes".to_string() };
                    let st_label = if stashes > 0 { format!("Stashes {stashes}") } else { "Stashes".to_string() };
                    (
                        // This pill lives in a right-to-left row, so buttons are added in reverse.
                        bar_button(ui, "\u{f013}", "", false, true).on_hover_text("Settings (\u{2318},)"),
                        bar_button(ui, "\u{f187}", &st_label, cur == Tab::Stash, true).on_hover_text("Stashes (\u{2318}4)"),
                        bar_button(ui, "\u{f15c}", &lc_label, cur == Tab::Commit, true).on_hover_text("Changes (\u{2318}3)"),
                        bar_button(ui, "\u{f1da}", "Commits", cur == Tab::Log, true).on_hover_text("Commits (\u{2318}2)"),
                        bar_button(ui, "\u{f07c}", "Workspace", cur == Tab::Folder, true).on_hover_text("Workspace (\u{2318}1)"),
                    )
                });
                if set_r.clicked() {
                    *show_settings = true;
                }
                if folder_r.clicked() {
                    view.tab = Tab::Folder;
                }
                if lc.clicked() {
                    view.tab = Tab::Commit;
                }
                if ac.clicked() {
                    view.tab = Tab::Log;
                }
                if st.clicked() {
                    view.tab = Tab::Stash;
                }
                if before != view.tab {
                    view.diff = None;
                    view.commit_selection = None;
                    if view.tab == Tab::Commit {
                        view.jobs.load_status();
                    } else if view.tab == Tab::Folder {
                        view.folder.ensure_loaded();
                    }
                }

                if let Some(b) = &view.busy {
                    ui.spinner().on_hover_text(format!("{b}\n{}", view.progress));
                }
            });
        });
        ui.add_space(7.0);
    });
}
