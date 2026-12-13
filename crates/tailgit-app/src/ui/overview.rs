//! Workspace overview: shown in the Workspace view while no file is open.
//! Branch sync summary, uncommitted / outgoing / incoming cards and the changed files.

use eframe::egui::{self, Color32, RichText};
use git_core::repo_state::RepoState;

use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::theme::sys;

pub fn show(ui: &mut egui::Ui, view: &mut RepoView, settings: &crate::settings::Settings) {
    let dark = ui.visuals().dark_mode;
    let busy = view.busy.is_some();
    let branch = view.log.data.as_ref().and_then(|d| d.refs.current_branch()).cloned();
    let detached = view.log.data.as_ref().and_then(|d| d.refs.head.hash().map(|h| h[..8.min(h.len())].to_string()));
    let (ahead, behind) = branch.as_ref().map(|b| (b.ahead, b.behind)).unwrap_or((0, 0));
    let upstream = branch.as_ref().and_then(|b| b.upstream.clone());
    let changes = view.change_count();
    let stat = view.overview.stat;
    let mut action: Option<Action> = None;

    egui::ScrollArea::vertical().id_salt("overview").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(6.0);
        // Header: title + state chip, sync sentence, Review button.
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Workspace Overview").size(15.0).strong());
                    let (chip, tint) = if view.state != RepoState::Normal {
                        (format!("{} in progress", view.state.label()), sys::orange(dark))
                    } else if changes == 0 {
                        ("clean".to_string(), ui.visuals().weak_text_color())
                    } else {
                        (format!("{changes} change{}", if changes == 1 { "" } else { "s" }), sys::orange(dark))
                    };
                    chip_label(ui, &chip, tint);
                });
                ui.add_space(2.0);
                let mut job = egui::text::LayoutJob::default();
                let weak = ui.visuals().weak_text_color();
                let strong = ui.visuals().strong_text_color();
                let body = egui::FontId::proportional(12.5);
                let mono = egui::FontId::monospace(12.0);
                let mut add = |t: &str, f: &egui::FontId, c: Color32| job.append(t, 0.0, egui::TextFormat::simple(f.clone(), c));
                match (&branch, &upstream) {
                    (Some(b), Some(u)) => {
                        add("Branch ", &body, weak);
                        add(&b.name, &mono, strong);
                        let sync = match (ahead, behind) {
                            (0, 0) => " is up to date with ".to_string(),
                            (a, 0) => format!(" is {a} commit{} ahead of ", plural(a)),
                            (0, b) => format!(" is {b} commit{} behind ", plural(b)),
                            (a, b) => format!(" is {a} commit{} ahead and {b} commit{} behind ", plural(a), plural(b)),
                        };
                        add(&sync, &body, weak);
                        add(u, &mono, strong);
                        add(".", &body, weak);
                    }
                    (Some(b), None) => {
                        add("Branch ", &body, weak);
                        add(&b.name, &mono, strong);
                        add(" has no upstream branch.", &body, weak);
                    }
                    _ => {
                        add("HEAD is detached", &body, weak);
                        if let Some(h) = &detached {
                            add(" at ", &body, weak);
                            add(h, &mono, strong);
                        }
                        add(".", &body, weak);
                    }
                }
                ui.label(job);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if changes > 0 {
                    format!("Review {changes} changed file{} \u{2192}", if changes == 1 { "" } else { "s" })
                } else {
                    "Open Changes \u{2192}".to_string()
                };
                if ui.add(egui::Button::new(label).corner_radius(8.0)).clicked() {
                    action = Some(Action::Changes);
                }
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Metric cards.
        let gap = 10.0;
        let w = ((ui.available_width() - 2.0 * gap) / 3.0 - 1.0).max(150.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            card(ui, w, dark, "UNCOMMITTED", &format!("{changes} file{}", if changes == 1 { "" } else { "s" }), sys::orange(dark), |ui| {
                ui.label(RichText::new(format!("+{} insertions, \u{2212}{} deletions", stat.insertions, stat.deletions)).small().weak());
                if ui.add_enabled(!busy && changes > 0, small_button("Stash\u{2026}")).clicked() {
                    action = Some(Action::Stash);
                }
            });
            let up = upstream.clone().unwrap_or_else(|| "no upstream".into());
            card(ui, w, dark, "OUTGOING (PUSH)", &format!("{ahead} commit{}", plural(ahead)), sys::green(dark), |ui| {
                ui.label(RichText::new(if ahead > 0 { format!("Ready for {up}") } else { format!("Nothing to push to {up}") }).small().weak());
                if ui.add_enabled(!busy && branch.is_some(), small_button("\u{2191} Push\u{2026}")).clicked() {
                    action = Some(Action::Push);
                }
            });
            card(ui, w, dark, "INCOMING (PULL)", &format!("{behind} commit{}", plural(behind)), sys::teal(dark), |ui| {
                let fetched = match view.overview.last_fetch {
                    Some(t) => format!("Last fetched {}", crate::ui::relative_time(t)),
                    None => "Never fetched".into(),
                };
                ui.label(RichText::new(fetched).small().weak());
                ui.horizontal(|ui| {
                    if ui.add_enabled(!busy && upstream.is_some(), small_button("\u{2193} Pull")).clicked() {
                        action = Some(Action::Run(Op::Pull(settings.pull_modes()[0].1)));
                    }
                    if ui.add_enabled(!busy, small_button("\u{27f3} Fetch")).clicked() {
                        action = Some(Action::Run(Op::Fetch));
                    }
                });
            });
        });
        ui.add_space(14.0);

        // Changed files.
        ui.label(crate::ui::branch_tree::section_title(ui, "Changed files", changes));
        ui.add_space(4.0);
        if view.status.is_empty() {
            ui.label(RichText::new("Working tree clean").weak());
        }
        let total = view.status.len();
        for e in view.status.iter().filter(|e| !e.is_ignored()).take(8) {
            let code = if e.is_conflicted() { 'U' } else if e.index != ' ' && e.index != '?' { e.index } else { e.worktree };
            egui::Frame::new()
                .fill(crate::theme::elevated(dark))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if crate::ui::file_label(ui, crate::ui::status_kind(code), &e.path, false).clicked() {
                        action = Some(Action::OpenFile(e.clone()));
                    }
                });
            ui.add_space(3.0);
        }
        if total > 8 && ui.link(format!("and {} more\u{2026}", total - 8)).clicked() {
            action = Some(Action::Changes);
        }
    });

    match action {
        Some(Action::Changes) => crate::ui::switch_tab(view, Tab::Commit),
        Some(Action::Push) => crate::ui::request_push(view),
        Some(Action::Stash) => {
            view.dialog = Some(crate::ui::dialogs::Dialog::Stash { message: String::new(), untracked: false, keep_index: false })
        }
        Some(Action::Run(op)) => view.run(op),
        Some(Action::OpenFile(e)) => {
            crate::ui::switch_tab(view, Tab::Commit);
            let staged = e.is_staged() && !e.is_unstaged();
            view.open_status_diff(&e, staged);
        }
        None => {}
    }
}

enum Action {
    Changes,
    Push,
    Stash,
    Run(Op),
    OpenFile(git_core::status::StatusEntry),
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn small_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).size(11.5)).corner_radius(6.0)
}

fn chip_label(ui: &mut egui::Ui, text: &str, tint: Color32) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(crate::theme::elevated(dark))
        .stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
        .corner_radius(255.0)
        .inner_margin(egui::Margin::symmetric(8, 1))
        .show(ui, |ui| ui.label(RichText::new(text).monospace().size(11.0).color(tint)));
}

fn card(ui: &mut egui::Ui, width: f32, dark: bool, title: &str, value: &str, tint: Color32, extra: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(crate::theme::elevated(dark))
        .stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(width - 26.0);
            ui.vertical(|ui| {
                let mut t = egui::text::LayoutJob::default();
                let mut fmt = egui::TextFormat::simple(egui::FontId::proportional(10.5), ui.visuals().weak_text_color());
                fmt.extra_letter_spacing = 0.6;
                t.append(title, 0.0, fmt);
                ui.label(t);
                ui.label(RichText::new(value).size(20.0).strong().color(tint));
                extra(ui);
            });
        });
}
