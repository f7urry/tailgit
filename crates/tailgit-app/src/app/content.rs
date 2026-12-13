//! Central layout: branch sidebar and the per-tab panels.

use std::path::PathBuf;

use eframe::egui;

use super::widgets::sidebar;
use crate::repo::{RepoView, Tab};
use crate::settings::{Settings, SplitOrientation};
use crate::ui::{self, PaneLayout};

/// Three-dot grip drawn in the gap between two resizable panes.
fn grip(ui: &egui::Ui, center: egui::Pos2, vertical: bool, dark: bool) {
    let color = if dark { egui::Color32::from_gray(120) } else { egui::Color32::from_gray(150) };
    for k in -1..=1 {
        let off = k as f32 * 6.0;
        let pos = if vertical { center + egui::vec2(0.0, off) } else { center + egui::vec2(off, 0.0) };
        ui.painter().circle_filled(pos, 1.6, color);
    }
}

/// Full-height branch sidebar (Fork / Finder layout), under the window controls.
pub(super) fn sidebar_panel(
    ui: &mut egui::Ui,
    view: &mut RepoView,
    settings: &mut Settings,
    lay: PaneLayout,
    show_sidebar: bool,
    dark: bool,
    open_request: &mut Option<PathBuf>,
) {
    let full_w = ui.ctx().content_rect().width();
    if (show_sidebar && lay == PaneLayout::All) || lay == PaneLayout::Left {
        let panel = egui::Panel::left("branches");
        let panel = if lay == PaneLayout::Left { panel.exact_size(full_w - 16.0).resizable(false) } else { panel.resizable(true) };
        let resp = panel
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::var(dark, "sidebar-bg"))
                    .inner_margin(egui::Margin { left: 12, right: 12, top: 48, bottom: 8 }),
            )
            .show_separator_line(false)
            .default_size(260.0)
            .show(ui, |ui| {
                // Title-bar strip above the sidebar drags the window.
                // 48px header strip (same height as the toolbar): traffic lights on the left,
                // repository switcher right-aligned; the empty part drags the window.
                let strip = egui::Rect::from_min_size(ui.max_rect().min - egui::vec2(12.0, 48.0), egui::vec2(ui.max_rect().width() + 24.0, 48.0));
                let drag = ui.interact(strip, egui::Id::unique("sidebar_drag"), egui::Sense::drag());
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let header = egui::Rect::from_min_max(egui::pos2(strip.left() + 84.0, strip.top()), egui::pos2(ui.max_rect().right(), strip.bottom()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(header).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                    super::toolbar::repo_switcher(ui, view, settings, open_request);
                });
                sidebar(ui, view, settings);
            });
        let r = resp.response.rect;
        // Hairline right border, full window height.
        ui.painter().vline(r.right() - 0.5, r.y_range(), egui::Stroke::new(1.0, crate::theme::var(dark, "window-border").gamma_multiply(0.6)));
    }
}

/// The main area for the active tab (log, changes, stashes or folder) and its details/diff panes.
pub(super) fn tab_panels(
    ui: &mut egui::Ui,
    view: &mut RepoView,
    settings: &mut Settings,
    lay: PaneLayout,
    show_details: bool,
    dark: bool,
    open_request: &mut Option<PathBuf>,
) {
    let isl = |o| crate::theme::island(dark, o);
    match view.tab {
        _ if lay == PaneLayout::Left => {}
        Tab::Log if lay == PaneLayout::Right => {
            egui::CentralPanel::default().frame(isl((6, 6, 0, 3))).show(ui, |ui| ui::details::show(ui, view));
        }
        Tab::Log => {
            let prev_main = view.log.selected_hash.clone();
            let prev_split = view.split.as_ref().and_then(|s| s.selected_hash.clone());
            if lay == PaneLayout::All && show_details {
                let out = egui::Panel::right("details")
                    .frame(isl((3, 6, 0, 3)))
                    .show_separator_line(false)
                    .resizable(true)
                    .default_size(380.0)
                    .show(ui, |ui| ui::details::show(ui, view));
                let r = out.response.rect;
                grip(ui, egui::pos2(r.left(), r.center().y), true, dark);
            }
            if view.diff.is_some() {
                let mut keep = true;
                let r = egui::Panel::bottom("log_diff")
                    .frame(isl((3, 3, 3, 3)))
                    .show_separator_line(false)
                    .resizable(true)
                    .default_size(320.0)
                    .show(ui, |ui| {
                        let mut sbs = settings.side_by_side;
                        let out = ui::diff_view::show(ui, view.diff.as_mut().expect("diff"), &mut sbs, true);
                        keep = out.keep;
                        if sbs != settings.side_by_side {
                            settings.side_by_side = sbs;
                            settings.save();
                        }
                    })
                    .response
                    .rect;
                grip(ui, egui::pos2(r.center().x, r.top() + 1.5), false, dark);
                if !keep {
                    view.diff = None;
                }
            }
            if view.split.is_some() {
                // Split view: each log gets its own island card, so the central panel is just a gap.
                let gap = egui::Frame::new().outer_margin(egui::Margin { left: 3, right: 3, top: 0, bottom: 3 });
                egui::CentralPanel::default().frame(gap).show(ui, |ui| {
                    split_logs(ui, view, settings.split_orientation, dark);
                });
            } else {
                egui::CentralPanel::default().frame(isl((3, 3, 0, 3))).show(ui, |ui| {
                    ui::log_table::filter_bar(ui, view);
                    ui.add_space(4.0);
                    ui::log_table::table(ui, view);
                });
            }
            view.sync_split_focus(prev_main, prev_split);
            if std::mem::take(&mut view.filters_applied) {
                settings.set_log_filters(&view.root, view.saved_filters());
            }
        }
        Tab::Commit | Tab::Stash => {
            let list = |ui: &mut egui::Ui, view: &mut RepoView| {
                if view.tab == Tab::Commit {
                    ui::commit_panel::show(ui, view)
                } else {
                    ui::stash_panel::show(ui, view)
                }
            };
            if lay == PaneLayout::Center {
                egui::CentralPanel::default().frame(isl((6, 6, 0, 3))).show(ui, |ui| list(ui, view));
            } else if lay == PaneLayout::All {
                let r = egui::Panel::left("tab_left")
                    .frame(isl((3, 3, 0, 3)))
                    .show_separator_line(false)
                    .resizable(true)
                    .default_size(440.0)
                    .show(ui, |ui| list(ui, view))
                    .response
                    .rect;
                grip(ui, egui::pos2(r.right(), r.center().y), true, dark);
            }
            let mut action = None;
            if lay != PaneLayout::Center {
            egui::CentralPanel::default()
                .frame(isl((if lay == PaneLayout::Right { 6 } else { 3 }, 6, 0, 3)))
                .show(ui, |ui| {
                    match &mut view.diff {
                        Some(d) => {
                            let mut sbs = settings.side_by_side;
                            action = ui::diff_view::show(ui, d, &mut sbs, false).action;
                            if sbs != settings.side_by_side {
                                settings.side_by_side = sbs;
                                settings.save();
                            }
                        }
                        None => {
                            ui.centered_and_justified(|ui| ui.weak("Select a file to see its changes"));
                        }
                    }
                });
            }
            match action {
                Some(ui::diff_view::DiffAction::Run(op)) => view.run(op),
                Some(ui::diff_view::DiffAction::Confirm(d)) => view.dialog = Some(d),
                None => {}
            }
        }
        Tab::Folder if lay == PaneLayout::Right => {
            egui::CentralPanel::default()
                .frame(isl((6, 6, 0, 3)))
                .show(ui, |ui| ui::folder_panel::show_tree(ui, view, settings, open_request));
        }
        Tab::Folder => {
            if lay == PaneLayout::All {
                let out = egui::Panel::right("folder_tree")
                    .frame(isl((3, 6, 0, 3)))
                    .show_separator_line(false)
                    .resizable(true)
                    .default_size(320.0)
                    .show(ui, |ui| ui::folder_panel::show_tree(ui, view, settings, open_request));
                let r = out.response.rect;
                grip(ui, egui::pos2(r.left(), r.center().y), true, dark);
            }
            egui::CentralPanel::default().frame(isl((3, 3, 0, 3))).show(ui, |ui| {
                if view.folder.open_file.is_none() {
                    ui::overview::show(ui, view);
                } else {
                    ui::folder_panel::show_editor(ui, view);
                }
            });
        }
    }
}

/// Current checkout (main log) and the clicked branch (split log) in two resizable panes.
fn split_logs(ui: &mut egui::Ui, view: &mut RepoView, orientation: SplitOrientation, dark: bool) {
    let mut close = false;
    let (panel, margin) = match orientation {
        SplitOrientation::Vertical => (
            egui::Panel::right("split_log_v").default_size(ui.available_width() / 2.0).min_size(240.0),
            (6, 0, 0, 0),
        ),
        SplitOrientation::Horizontal => (
            egui::Panel::bottom("split_log_h").default_size(ui.available_height() / 2.0).min_size(120.0),
            (0, 0, 6, 0),
        ),
    };
    let r = panel
        .resizable(true)
        .show_separator_line(false)
        .frame(crate::theme::island(dark, margin))
        .show(ui, |ui| {
            ui.push_id("split_pane", |ui| {
                let branch = view.split_branch().unwrap_or_default().to_string();
                close = pane_label(ui, "Selected branch", &branch, crate::theme::sys::blue(dark), true);
                split_table(ui, view);
            });
        })
        .response
        .rect;
    match orientation {
        SplitOrientation::Vertical => grip(ui, egui::pos2(r.left() + 3.0, r.center().y), true, dark),
        SplitOrientation::Horizontal => grip(ui, egui::pos2(r.center().x, r.top() + 3.0), false, dark),
    }
    egui::CentralPanel::default().frame(crate::theme::island(dark, (0, 0, 0, 0))).show(ui, |ui| {
        ui::log_table::filter_bar(ui, view);
        ui.add_space(4.0);
        ui.push_id("main_pane", |ui| {
            let current = view.log.data.as_ref().and_then(|d| d.refs.head.branch_name()).unwrap_or("HEAD").to_string();
            let shown = view.log.inputs.branch.clone().unwrap_or_else(|| "All branches".into());
            let caption = if shown == current || shown == "HEAD" { "Current checkout" } else { "Branch" };
            pane_label(ui, caption, &shown, crate::theme::sys::green(dark), false);
            ui::log_table::table(ui, view);
        });
    });
    if close {
        view.close_split();
        view.log.inputs.branch = None;
        view.apply_filter();
    }
}

/// Caption above a split pane: branch icon, caption and branch name; returns true when closed.
fn pane_label(ui: &mut egui::Ui, caption: &str, branch: &str, color: egui::Color32, closable: bool) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new("\u{f126}").color(color));
        ui.label(egui::RichText::new(caption).weak());
        ui.label(egui::RichText::new(branch).strong().color(color));
        if closable {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("\u{f00d}").frame(false)).on_hover_text("Close split panel").clicked() {
                    close = true;
                }
            });
        }
    });
    ui.add_space(2.0);
    close
}

/// Draws the split log with the regular table by swapping it into `view.log` for the call.
fn split_table(ui: &mut egui::Ui, view: &mut RepoView) {
    let Some(mut split) = view.split.take() else { return };
    std::mem::swap(&mut view.log, &mut split);
    ui::log_table::table(ui, view);
    std::mem::swap(&mut view.log, &mut split);
    view.split = Some(split);
}
