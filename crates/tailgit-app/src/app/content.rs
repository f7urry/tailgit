//! Central layout: branch sidebar and the per-tab panels.

use std::path::PathBuf;

use eframe::egui;

use super::widgets::sidebar;
use crate::repo::{RepoView, Tab};
use crate::settings::{Settings, SplitOrientation};
use crate::ui::{self, PaneLayout};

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
        ui.painter().vline(r.right() - 0.5, r.y_range(), egui::Stroke::new(1.0, crate::theme::var(dark, "sidebar-border")));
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
                egui::Panel::right("details")
                    .frame(isl((3, 6, 0, 3)))
                    .show_separator_line(true)
                    .resizable(true)
                    .default_size(380.0)
                    .show(ui, |ui| ui::details::show(ui, view));
            }
            if view.diff.is_some() {
                let mut keep = true;
                let mut action = None;
                let header = view.diff_header();
                egui::Panel::bottom("log_diff")
                    .frame(isl((3, 3, 3, 3)))
                    .show_separator_line(true)
                    .resizable(true)
                    .default_size(320.0)
                    .show(ui, |ui| {
                        let mut sbs = settings.side_by_side;
                        let out = ui::diff_view::show(ui, view.diff.as_mut().expect("diff"), &mut sbs, true, &header);
                        keep = out.keep;
                        action = out.action;
                        if sbs != settings.side_by_side {
                            settings.side_by_side = sbs;
                            settings.save();
                        }
                    });
                if !keep {
                    view.diff = None;
                }
                if let Some(a) = action {
                    view.apply_diff_action(a);
                }
            }
            if view.split.is_some() {
                egui::CentralPanel::default().frame(crate::theme::flat(dark)).show(ui, |ui| {
                    split_logs(ui, view, settings.split_orientation, dark);
                });
            } else {
                egui::CentralPanel::default().frame(crate::theme::flat(dark)).show(ui, |ui| {
                    ui::log_table::filter_bar(ui, view);
                    ui::log_table::table(ui, view);
                });
            }
            view.sync_split_focus(prev_main, prev_split);
            if std::mem::take(&mut view.filters_applied) {
                settings.set_log_filters(&view.root, view.saved_filters());
            }
        }
        Tab::Commit | Tab::Stash => {
            let list = |ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings| {
                if view.tab == Tab::Commit {
                    ui::commit_panel::show(ui, view, settings)
                } else {
                    ui::stash_panel::show(ui, view)
                }
            };
            if lay == PaneLayout::Center {
                egui::CentralPanel::default().frame(isl((6, 6, 0, 3))).show(ui, |ui| list(ui, view, settings));
            } else if lay == PaneLayout::All {
                egui::Panel::left("tab_left")
                    .frame(isl((3, 3, 0, 3)))
                    .show_separator_line(true)
                    .resizable(true)
                    .default_size(440.0)
                    .min_size(260.0)
                    .show(ui, |ui| list(ui, view, settings));
            }
            let mut action = None;
            let header = view.diff_header();
            if lay != PaneLayout::Center {
            egui::CentralPanel::default()
                .frame(isl((if lay == PaneLayout::Right { 6 } else { 3 }, 6, 0, 3)))
                .show(ui, |ui| {
                    match &mut view.diff {
                        Some(d) => {
                            let mut sbs = settings.side_by_side;
                            action = ui::diff_view::show(ui, d, &mut sbs, false, &header).action;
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
            if let Some(a) = action {
                view.apply_diff_action(a);
            }
        }
        Tab::Folder if lay == PaneLayout::Right => {
            egui::CentralPanel::default()
                .frame(isl((6, 6, 0, 3)))
                .show(ui, |ui| ui::folder_panel::show_tree(ui, view, settings, open_request));
        }
        Tab::Folder => {
            if lay == PaneLayout::All {
                egui::Panel::right("folder_tree")
                    .frame(isl((3, 6, 0, 3)))
                    .show_separator_line(true)
                    .resizable(true)
                    .default_size(320.0)
                    .show(ui, |ui| ui::folder_panel::show_tree(ui, view, settings, open_request));
            }
            egui::CentralPanel::default().frame(isl((3, 3, 0, 3))).show(ui, |ui| {
                if view.folder.open_file.is_none() {
                    ui::overview::show(ui, view, settings);
                } else {
                    ui::folder_panel::show_editor(ui, view);
                }
            });
        }
    }
}

/// Shared filter bar above two resizable panes: current checkout (main log) and the clicked
/// branch (split log).
fn split_logs(ui: &mut egui::Ui, view: &mut RepoView, orientation: SplitOrientation, dark: bool) {
    // Full width above both panes: the filters apply to both logs.
    ui::log_table::filter_bar(ui, view);
    let mut close = false;
    let panel = match orientation {
        SplitOrientation::Vertical => {
            egui::Panel::right("split_log_v").default_size(ui.available_width() / 2.0).min_size(240.0)
        }
        SplitOrientation::Horizontal => {
            egui::Panel::bottom("split_log_h").default_size(ui.available_height() / 2.0).min_size(120.0)
        }
    };
    panel
        .resizable(true)
        .show_separator_line(true)
        .frame(crate::theme::flat(dark))
        .show(ui, |ui| {
            ui.push_id("split_pane", |ui| {
                let branch = view.split_branch().unwrap_or_default().to_string();
                close = pane_label(ui, "Selected branch", &branch, crate::theme::sys::blue(dark), true);
                split_table(ui, view);
            });
        });
    egui::CentralPanel::default().frame(crate::theme::flat(dark)).show(ui, |ui| {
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
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 8 }).show(ui, |ui| {
        // Fixed height, so the close button can't make one pane's header taller than the other's.
        let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().button_padding.y = 0.0;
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
    });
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
