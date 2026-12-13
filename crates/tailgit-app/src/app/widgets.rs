//! Small shared toolbar widgets.

use eframe::egui::{self, Color32};

use crate::repo::RepoView;
use crate::settings::Settings;
use crate::ui;

fn v(dark: bool, key: &str) -> Color32 {
    crate::theme::var(dark, key)
}

/// `0 1px 2px rgba(0,0,0,.05)` control shadow (none when the scheme sets `--ctrl-shadow: none`).
pub(super) fn ctrl_shadow(dark: bool) -> egui::Shadow {
    let on = crate::theme::css::palette(dark).shadow;
    let color = if !on { Color32::TRANSPARENT } else if dark { Color32::from_black_alpha(90) } else { Color32::from_black_alpha(13) };
    egui::Shadow { offset: [0, 1], blur: 2, spread: 0, color }
}

/// Elevated control box (`th-ctrl`): white fill, hairline border, soft shadow, 6px corners.
pub(super) fn ctrl_frame(dark: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(v(dark, "ctrl-bg"))
        .stroke(egui::Stroke::new(1.0, v(dark, "ctrl-border")))
        .corner_radius(6.0)
        .shadow(ctrl_shadow(dark))
}

/// Segmented button group in one control box (Pull | Push | Fetch); dividers via [`group_divider`].
pub(super) fn ctrl_group<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let dark = ui.visuals().dark_mode;
    ctrl_frame(dark)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(add).inner
        })
        .inner
}

/// Full-height 1px divider between buttons of a [`ctrl_group`].
pub(super) fn group_divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(1.0, GROUP_H), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, v(ui.visuals().dark_mode, "ctrl-divider"));
}

const GROUP_H: f32 = 24.0;

/// One button of a [`ctrl_group`]: tinted glyph, optional label and an incoming/outgoing count.
pub(super) fn group_button(ui: &mut egui::Ui, glyph: &str, label: &str, count: usize, tint: Color32, enabled: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let text_c = if enabled { v(dark, "ctrl-text") } else { v(dark, "text-muted") };
    let mut job = egui::text::LayoutJob::default();
    let mut g = egui::TextFormat::simple(egui::FontId::proportional(12.5), if enabled { tint } else { text_c });
    g.valign = egui::Align::Center;
    job.append(glyph, 0.0, g);
    if !label.is_empty() {
        let mut f = egui::TextFormat::simple(egui::FontId::proportional(12.0), text_c);
        f.valign = egui::Align::Center;
        job.append(label, 4.0, f);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let badge = (count > 0).then(|| ui.painter().layout_no_wrap(count.to_string(), egui::FontId::proportional(10.0), tint));
    let badge_w = badge.as_ref().map_or(0.0, |b| b.size().x + 10.0 + 5.0);
    let size = egui::vec2(galley.size().x + 20.0 + badge_w, GROUP_H);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let painter = ui.painter();
    if enabled && (resp.is_pointer_button_down_on() || resp.hovered()) {
        let a = if resp.is_pointer_button_down_on() { 15 } else { 8 };
        let c = if dark { Color32::from_white_alpha(a) } else { Color32::from_black_alpha(a) };
        painter.rect_filled(rect.shrink(1.0), 5.0, c);
    }
    let x = rect.left() + 10.0;
    painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley.clone(), text_c);
    if let Some(b) = badge {
        let br = egui::Rect::from_min_size(egui::pos2(x + galley.size().x + 5.0, rect.center().y - 7.5), egui::vec2(b.size().x + 10.0, 15.0));
        painter.rect_filled(br, 255.0, tint.gamma_multiply(0.15));
        painter.galley(egui::pos2(br.left() + 5.0, br.center().y - b.size().y / 2.0), b, tint);
    }
    resp
}

/// 28×28 button with 6px corners: `ctrl` draws the elevated control box ("+"), otherwise hover-only (gear).
pub(super) fn square_button(ui: &mut egui::Ui, glyph: &str, size: f32, ctrl: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let painter = ui.painter();
    if ctrl {
        painter.add(ctrl_shadow(dark).as_shape(rect, 6));
        let fill = if resp.is_pointer_button_down_on() {
            v(dark, "ctrl-press")
        } else if resp.hovered() {
            v(dark, "ctrl-hover")
        } else {
            v(dark, "ctrl-bg")
        };
        painter.rect(rect, 6.0, fill, egui::Stroke::new(1.0, v(dark, "ctrl-border")), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        painter.rect_filled(rect, 6.0, v(dark, "sidebar-hover"));
    }
    let color = if ctrl { v(dark, "ctrl-text") } else { v(dark, "text-secondary") };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(size), color);
    resp
}

/// Segmented control centered at (`cx`, `cy`): 8px-radius track, white 6px-radius active segment.
/// Items are (label, badge, selected, shortcut). Returns the clicked segment.
pub(super) fn segmented(ui: &mut egui::Ui, cx: f32, cy: f32, items: &[(&str, usize, bool, &str)]) -> Option<usize> {
    let dark = ui.visuals().dark_mode;
    let font = egui::FontId::proportional(12.0);
    let badge_font = egui::FontId::proportional(10.0);
    let painter = ui.painter().clone();
    let active_c = v(dark, "text-primary");
    let inactive_c = v(dark, "seg-inactive-text");
    let badge_c = v(dark, "badge-text");
    let segs: Vec<_> = items
        .iter()
        .map(|(label, badge, _, _)| {
            let g = painter.layout_no_wrap(label.to_string(), font.clone(), active_c);
            let bg = (*badge > 0).then(|| painter.layout_no_wrap(badge.to_string(), badge_font.clone(), badge_c));
            let w = g.size().x + 24.0 + bg.as_ref().map_or(0.0, |b| b.size().x + 12.0 + 6.0);
            (g, bg, w)
        })
        .collect();
    let total: f32 = segs.iter().map(|s| s.2).sum::<f32>() + 4.0;
    let outer = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(total, 28.0));
    painter.rect(outer, 8.0, v(dark, "seg-track-bg"), egui::Stroke::new(1.0, v(dark, "seg-track-border")), egui::StrokeKind::Inside);
    let mut x = outer.left() + 2.0;
    let mut clicked = None;
    for (i, ((g, bg, w), (label, _, selected, key))) in segs.into_iter().zip(items).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, outer.top() + 2.0), egui::vec2(w, outer.height() - 4.0));
        x += w;
        let resp = ui.interact(r, egui::Id::unique(("view_segment", i)), egui::Sense::click()).on_hover_text(format!("{label} ({key})"));
        if *selected {
            // 0 1px 3px rgba(0,0,0,.09) + 1px rgba(0,0,0,.06) ring.
            if crate::theme::css::palette(dark).shadow {
                let c = Color32::from_black_alpha(if dark { 115 } else { 23 });
                painter.add(egui::Shadow { offset: [0, 1], blur: 3, spread: 0, color: c }.as_shape(r, 6));
            }
            let ring = if dark { Color32::TRANSPARENT } else { Color32::from_black_alpha(15) };
            painter.rect(r, 6.0, v(dark, "seg-active-bg"), egui::Stroke::new(1.0, ring), egui::StrokeKind::Outside);
        }
        let color = if *selected || resp.hovered() { active_c } else { inactive_c };
        let mut tx = r.left() + 12.0;
        let ty = r.center().y - g.size().y / 2.0;
        painter.galley_with_override_text_color(egui::pos2(tx, ty), g.clone(), color);
        if *selected {
            // Faux semibold: a second pass offset by a fraction of a pixel.
            painter.galley_with_override_text_color(egui::pos2(tx + 0.35, ty), g.clone(), color);
        }
        tx += g.size().x + 6.0;
        if let Some(b) = bg {
            let br = egui::Rect::from_min_size(egui::pos2(tx, r.center().y - 7.5), egui::vec2(b.size().x + 12.0, 15.0));
            painter.rect_filled(br, 255.0, v(dark, "badge-bg"));
            painter.galley(egui::pos2(br.left() + 6.0, br.center().y - b.size().y / 2.0), b, badge_c);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Branch tree with the Stashes section pinned to the bottom of the sidebar.
pub(super) fn sidebar(ui: &mut egui::Ui, view: &mut RepoView, settings: &mut Settings) {
    // The stash section's height from the last frame decides how tall the tree may be.
    let id = egui::Id::unique("sidebar_stash_h");
    let stash_h: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(120.0);
    let w = ui.available_width();
    let tree_h = (ui.available_height() - stash_h - 12.0).max(80.0);
    ui.allocate_ui_with_layout(egui::vec2(w, tree_h), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_height(tree_h);
        ui::branch_tree::show(ui, view, settings);
    });
    let top = ui.cursor().top();
    ui.add_space(6.0);
    // Full-width hairline above the pinned Stashes drawer (spans the sidebar's 12px side margins).
    let x = ui.max_rect().x_range().expand(12.0);
    ui.painter().hline(x, ui.cursor().top() - 0.5, egui::Stroke::new(1.0, crate::theme::var(ui.visuals().dark_mode, "ctrl-divider")));
    ui.add_space(6.0);
    let section = ui.scope(|ui| ui::stash_sidebar::show(ui, view, settings)).response.rect;
    let h = section.bottom() - top;
    if (h - stash_h).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, h));
        ui.ctx().request_repaint();
    }
}
