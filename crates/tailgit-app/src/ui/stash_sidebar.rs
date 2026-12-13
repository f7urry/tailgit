//! Collapsible Stashes section at the bottom of the branch sidebar:
//! stash rows with hover Apply / Drop chips; clicking one shows it in the center.

use eframe::egui::{self, RichText};

use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::settings::Settings;
use crate::ui::dialogs::{self, Dialog};

/// `⌘4` sets this so the next frame expands the section.
pub fn reveal_id() -> egui::Id {
    egui::Id::unique("stash_sidebar_reveal")
}

pub fn show(ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings) {
    let dark = ui.visuals().dark_mode;
    if ui.ctx().data_mut(|d| d.remove_temp::<bool>(reveal_id())).unwrap_or(false) && settings.stashes_collapsed {
        settings.stashes_collapsed = false;
        settings.save();
    }
    let busy = view.busy.is_some();
    let mut op: Option<Op> = None;
    let mut dialog: Option<Dialog> = None;
    let mut select: Option<String> = None;

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let chevron = if settings.stashes_collapsed { "\u{25b6}" } else { "\u{25bc}" };
        let title = crate::ui::branch_tree::section_title(ui, "Stashes", view.stashes.len());
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &format!("{chevron}  "),
            0.0,
            egui::TextFormat::simple(egui::FontId::proportional(9.0), ui.visuals().weak_text_color()),
        );
        job.sections.extend(title.sections.into_iter().map(|mut s| {
            s.byte_range = s.byte_range.start + job.text.len()..s.byte_range.end + job.text.len();
            s
        }));
        job.text.push_str(&title.text);
        if ui.add(egui::Button::new(job).frame(false)).clicked() {
            settings.stashes_collapsed = !settings.stashes_collapsed;
            settings.save();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let plus = RichText::new("+").size(15.0).color(crate::theme::var(dark, "text-secondary"));
            if ui
                .add_enabled(!busy, egui::Button::new(plus).frame_when_inactive(false).corner_radius(4.0).min_size(egui::vec2(20.0, 20.0)))
                .on_hover_text("Stash changes… (\u{2318}\u{21e7}S)")
                .clicked()
            {
                dialog = Some(Dialog::Stash { message: String::new(), untracked: false, keep_index: false });
            }
        });
    });
    if settings.stashes_collapsed {
        apply(view, op, dialog, select);
        return;
    }
    if view.stashes.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new("No stashes").size(11.0).color(crate::theme::var(dark, "text-muted")));
        });
    }
    egui::ScrollArea::vertical()
        .id_salt("stash_sidebar")
        .max_height(220.0)
        .min_scrolled_height((view.stashes.len() as f32 * 52.0).min(220.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for s in &view.stashes {
                let selected = view.tab == Tab::Stash && view.stash_selected.as_deref() == Some(s.hash.as_str());
                let id = egui::Id::unique(("stash_row", &s.hash));
                let hovered = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                let fill = if selected {
                    crate::theme::pill_active(dark)
                } else if hovered {
                    crate::theme::elevated(dark)
                } else {
                    crate::theme::pill_bg(dark)
                };
                let frame = egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&s.selector).monospace().size(11.0).color(crate::theme::sys::orange(dark)));
                            if hovered || selected {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if chip(ui, "Drop", crate::theme::sys::red(dark), !busy).clicked() {
                                        dialog = dialogs::confirm(
                                            "Drop Stash",
                                            format!("Drop {} \"{}\"? This cannot be undone from TailGIT.", s.selector, s.message),
                                            Op::StashDrop(s.selector.clone()),
                                            true,
                                        );
                                    }
                                    if chip(ui, "Apply", crate::theme::sys::green(dark), !busy).clicked() {
                                        op = Some(Op::StashApply { selector: s.selector.clone(), index: false });
                                    }
                                });
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(&s.message).size(11.5).weak()).truncate());
                    });
                let r = ui.interact(frame.response.rect, id.with("click"), egui::Sense::click());
                ui.ctx().data_mut(|d| d.insert_temp(id, r.hovered() || frame.response.contains_pointer()));
                if r.clicked() {
                    select = Some(s.hash.clone());
                }
                r.on_hover_text(crate::ui::format_time(s.time)).context_menu(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
                    let sel = s.selector.clone();
                    for (label, o) in [
                        ("Apply", Op::StashApply { selector: sel.clone(), index: false }),
                        ("Apply (restore index)", Op::StashApply { selector: sel.clone(), index: true }),
                        ("Pop", Op::StashPop { selector: sel.clone(), index: false }),
                    ] {
                        if ui.button(label).clicked() {
                            op = Some(o);
                            ui.close();
                        }
                    }
                    if ui.button("Unstash as Branch…").clicked() {
                        dialog = Some(Dialog::StashBranch { selector: sel.clone(), name: String::new() });
                        ui.close();
                    }
                    if ui.button("Drop…").clicked() {
                        dialog = dialogs::confirm(
                            "Drop Stash",
                            format!("Drop {} \"{}\"? This cannot be undone from TailGIT.", s.selector, s.message),
                            Op::StashDrop(sel.clone()),
                            true,
                        );
                        ui.close();
                    }
                });
                ui.add_space(3.0);
            }
        });
    apply(view, op, dialog, select);
}

fn apply(view: &mut RepoView, op: Option<Op>, dialog: Option<Dialog>, select: Option<String>) {
    if let Some(h) = select {
        if view.tab != Tab::Stash {
            view.diff = None;
            view.commit_selection = None;
        }
        view.tab = Tab::Stash;
        if view.stash_selected.as_deref() != Some(h.as_str()) {
            view.diff = None;
            view.stash_selected = Some(h.clone());
            view.stash_details = None;
            view.jobs.load_stash_details(h);
        }
    }
    if let Some(d) = dialog {
        view.dialog = Some(d);
    }
    if let Some(o) = op {
        view.run(o);
    }
}

/// Small tinted action chip (Apply / Drop).
fn chip(ui: &mut egui::Ui, label: &str, tint: egui::Color32, enabled: bool) -> egui::Response {
    let b = egui::Button::new(RichText::new(label).size(10.5).color(tint))
        .fill(tint.gamma_multiply(0.16))
        .stroke(egui::Stroke::NONE)
        .corner_radius(4.0)
        .min_size(egui::vec2(0.0, 16.0));
    ui.add_enabled(enabled, b)
}
