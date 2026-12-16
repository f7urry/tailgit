//! Commit tool window: staged / unstaged / untracked / conflicted files and the commit message.

use eframe::egui::{self, RichText};
use git_core::status::StatusEntry;

use crate::ops::Op;
use crate::repo::RepoView;
use crate::ui::dialogs::{self, Dialog};
use crate::ui::{file_label, status_kind};

enum Action {
    Op(Op),
    Dialog(Dialog),
    Diff(StatusEntry, bool),
    Resolve,
    Amend(bool),
}

pub fn show(ui: &mut egui::Ui, view: &mut RepoView) {
    let mut actions: Vec<Action> = Vec::new();
    let conflicts: Vec<StatusEntry> = view.conflicts().cloned().collect();
    let staged: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_staged()).cloned().collect();
    let unstaged: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_unstaged()).cloned().collect();
    let untracked: Vec<StatusEntry> = view.status.iter().filter(|e| e.is_untracked()).cloned().collect();
    let selection = view.commit_selection.clone();
    let busy = view.busy.is_some();

    if let Some(e) = &view.status_error {
        ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
    }

    let dark = ui.visuals().dark_mode;
    let v = |k: &str| crate::theme::var(dark, k);
    let (muted, secondary) = (v("text-muted"), v("text-secondary"));
    let fid = ui.make_persistent_id("commit_file_filter");
    let mut filter: String = ui.data_mut(|d| d.get_temp(fid)).unwrap_or_default();

    egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8))).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        // ---- amend + message + commit buttons
        ui.horizontal(|ui| {
            let mut amend = view.amend;
            if ui.checkbox(&mut amend, "Amend").changed() {
                actions.push(Action::Amend(amend));
            }
            ui.label(RichText::new(format!("{} staged", staged.len())).size(12.0).color(secondary));
        });
        ui.add_space(2.0);
        ui.label(RichText::new("Commit Message").size(12.5).color(v("text-primary")));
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
        ui.horizontal(|ui| {
            let can_commit = !busy
                && conflicts.is_empty()
                && !view.commit_message.trim().is_empty()
                && (!staged.is_empty() || view.amend);
            let msg = view.commit_message.clone();
            let label = if view.amend { "Amend Commit" } else { "Commit" };
            if design_button(ui, "", label, BtnKind::Normal, can_commit).clicked() {
                actions.push(Action::Op(Op::Commit { message: msg.clone(), amend: view.amend, push_after: false }));
            }
            if design_button(ui, "", "Commit and Push\u{2026}", BtnKind::Primary, can_commit).clicked() {
                actions.push(Action::Op(Op::Commit { message: msg, amend: view.amend, push_after: true }));
            }
            if !conflicts.is_empty() {
                ui.colored_label(crate::theme::sys::orange(dark), "Resolve conflicts first");
            }
        });
        ui.add_space(4.0);
        let r = ui.max_rect();
        ui.painter().hline(r.x_range(), ui.cursor().top(), egui::Stroke::new(1.0, v("border")));
        ui.add_space(6.0);

        // ---- toolbar: Stage All / Unstage All / Rollback + file filter
        ui.horizontal(|ui| {
            if design_button(ui, "\u{f00c}", "Stage All", BtnKind::Normal, !busy).clicked() {
                actions.push(Action::Op(Op::StageAll));
            }
            let staged_paths: Vec<String> = staged.iter().map(|e| e.path.clone()).collect();
            if design_button(ui, "\u{f066}", "Unstage All", BtnKind::Normal, !busy && !staged_paths.is_empty()).clicked() {
                actions.push(Action::Op(Op::Unstage(staged_paths)));
            }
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
            if design_button(ui, "\u{f0e2}", "Rollback", BtnKind::Normal, !busy && !targets.is_empty())
                .on_hover_text(hover)
                .clicked()
            {
                actions.push(Action::Dialog(rollback_dialog(&targets)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                                .desired_width(ui.available_width().clamp(80.0, 200.0)),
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
            });
        });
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
                            ui.horizontal(|ui| {
                                if file_label(ui, git_core::log::ChangeKind::Unmerged, &e.path, sel).clicked() {
                                    actions.push(Action::Diff(e.clone(), false));
                                }
                                ui.weak(e.conflict_description());
                            });
                        }
                    });
                }
                section(ui, "Staged Changes", "st_staged", &keep(&staged), true, &selection, &mut actions);
                section(ui, "Changes", "st_unstaged", &keep(&unstaged), false, &selection, &mut actions);
                section(ui, "Unversioned Files", "st_untracked", &keep(&untracked), false, &selection, &mut actions);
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

fn section(
    ui: &mut egui::Ui,
    title: &str,
    id: &str,
    entries: &[StatusEntry],
    staged: bool,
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
            egui::Frame::new()
                .fill(crate::theme::var(dark, "ctrl-bg"))
                .corner_radius(9.0)
                .inner_margin(egui::Margin::symmetric(7, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(entries.len().to_string()).size(11.0).color(crate::theme::var(dark, "text-secondary")));
                });
        })
        .body(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for e in entries {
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
                        let r = file_label(ui, status_kind(code), &e.path, sel);
                        let r = match &e.orig_path {
                            Some(o) => r.on_hover_text(format!("{o} \u{2192} {}", e.path)),
                            None => r,
                        };
                        if r.clicked() {
                            actions.push(Action::Diff(e.clone(), staged));
                        }
                        r.context_menu(|ui| entry_menu(ui, e, staged, actions));
                    });
                });
                let rr = row.response.rect;
                ui.painter().hline(rr.x_range(), rr.bottom(), egui::Stroke::new(1.0, crate::theme::var(dark, "border")));
            }
        });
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
        job.append("  ", 0.0, fmt(12.0));
    }
    job.append(label, 0.0, fmt(12.5));
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
        ui.add_enabled(
            enabled,
            egui::Button::new(job).fill(fill).stroke(egui::Stroke::new(1.0, stroke)).corner_radius(6.0).min_size(egui::vec2(0.0, 28.0)),
        )
    })
    .inner
}

fn entry_menu(ui: &mut egui::Ui, e: &StatusEntry, staged: bool, actions: &mut Vec<Action>) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let paths = vec![e.path.clone()];
    if ui.button("Show Diff").clicked() {
        actions.push(Action::Diff(e.clone(), staged));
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
