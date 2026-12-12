//! Small shared toolbar widgets.

use eframe::egui::{self, Color32, RichText};

use crate::repo::RepoView;
use crate::settings::Settings;
use crate::ui;

/// Rounded pill container (sync cluster).
pub(super) fn pill_frame<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(crate::theme::pill_bg(dark))
        .stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
        .corner_radius(255.0)
        .inner_margin(egui::Margin::symmetric(2, 2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(add).inner
        })
        .inner
}

/// Pill button: tinted glyph, optional label and a count badge.
pub(super) fn sync_button(ui: &mut egui::Ui, glyph: &str, label: &str, count: usize, tint: Color32, enabled: bool) -> egui::Response {
    let text_c = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let mut job = egui::text::LayoutJob::default();
    job.append(glyph, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.5), if enabled { tint } else { text_c }));
    if !label.is_empty() {
        job.append(&format!(" {label}"), 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.5), text_c));
    }
    if count > 0 {
        let mut f = egui::TextFormat::simple(egui::FontId::proportional(11.0), tint);
        f.background = tint.gamma_multiply(0.18);
        job.append(" ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), tint));
        job.append(&format!(" {count} "), 0.0, f);
    }
    let b = egui::Button::new(job).frame_when_inactive(false).corner_radius(255.0).min_size(egui::vec2(0.0, 24.0));
    ui.add_enabled(enabled, b)
}

/// 28px round icon button; `filled` draws it on a pill background.
pub(super) fn round_button(ui: &mut egui::Ui, glyph: &str, filled: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let mut b = egui::Button::new(RichText::new(glyph).size(13.0)).corner_radius(255.0).min_size(egui::vec2(28.0, 28.0));
    b = if filled {
        b.fill(crate::theme::pill_bg(dark)).stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
    } else {
        b.frame_when_inactive(false)
    };
    ui.add(b)
}

/// Text-only segmented control centered at (`cx`, `cy`); items are (label, badge, selected, shortcut).
/// Returns the clicked segment.
pub(super) fn segmented(ui: &mut egui::Ui, cx: f32, cy: f32, items: &[(&str, usize, bool, &str)]) -> Option<usize> {
    let dark = ui.visuals().dark_mode;
    let font = egui::FontId::proportional(12.5);
    let badge_font = egui::FontId::proportional(10.5);
    let painter = ui.painter().clone();
    let strong = ui.visuals().strong_text_color();
    let weak = ui.visuals().weak_text_color();
    let amber = crate::theme::sys::orange(dark);
    let segs: Vec<_> = items
        .iter()
        .map(|(label, badge, selected, _)| {
            let g = painter.layout_no_wrap(label.to_string(), font.clone(), if *selected { strong } else { weak });
            let bg = (*badge > 0).then(|| painter.layout_no_wrap(badge.to_string(), badge_font.clone(), amber));
            let w = g.size().x + 28.0 + bg.as_ref().map_or(0.0, |b| b.size().x + 16.0);
            (g, bg, w)
        })
        .collect();
    let total: f32 = segs.iter().map(|s| s.2).sum::<f32>() + 8.0;
    let outer = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(total, 30.0));
    painter.rect(outer, 255.0, crate::theme::pill_bg(dark), egui::Stroke::new(1.0, crate::theme::border(dark)), egui::StrokeKind::Inside);
    let mut x = outer.left() + 4.0;
    let mut clicked = None;
    for (i, ((g, bg, w), (label, _, selected, key))) in segs.into_iter().zip(items).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, outer.top() + 3.0), egui::vec2(w, outer.height() - 6.0));
        x += w;
        let resp = ui.interact(r, egui::Id::unique(("view_segment", i)), egui::Sense::click()).on_hover_text(format!("{label} ({key})"));
        if *selected {
            painter.rect_filled(r, 255.0, crate::theme::pill_active(dark));
        } else if resp.hovered() {
            painter.rect_filled(r, 255.0, crate::theme::pill_hover(dark));
        }
        let color = if *selected || resp.hovered() { strong } else { weak };
        let mut tx = r.left() + 14.0;
        painter.galley_with_override_text_color(egui::pos2(tx, r.center().y - g.size().y / 2.0), g.clone(), color);
        tx += g.size().x + 6.0;
        if let Some(b) = bg {
            let br = egui::Rect::from_min_size(egui::pos2(tx, r.center().y - 8.0), egui::vec2(b.size().x + 10.0, 16.0));
            painter.rect(br, 255.0, amber.gamma_multiply(0.2), egui::Stroke::new(1.0, amber.gamma_multiply(0.2)), egui::StrokeKind::Inside);
            painter.galley(egui::pos2(br.left() + 5.0, br.center().y - b.size().y / 2.0), b, amber);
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
    ui.separator();
    let section = ui.scope(|ui| ui::stash_sidebar::show(ui, view, settings)).response.rect;
    let h = section.bottom() - top;
    if (h - stash_h).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, h));
        ui.ctx().request_repaint();
    }
}
