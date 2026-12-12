//! Transient toast notifications stacked over the bottom-right corner.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

const LIFETIME: Duration = Duration::from_secs(3);
const MAX: usize = 3;

pub struct Toast {
    pub ok: bool,
    pub text: String,
    pub at: Instant,
    id: u64,
}

/// Adds a toast, keeping only the newest few.
pub fn push(toasts: &mut Vec<Toast>, ok: bool, text: String) {
    let id = toasts.last().map_or(0, |t| t.id + 1);
    // The first line is enough for a toast; the full text stays in Output.
    let text = text.lines().next().unwrap_or_default().to_string();
    toasts.push(Toast { ok, text, at: Instant::now(), id });
    if toasts.len() > MAX {
        toasts.remove(0);
    }
}

/// Paints the toasts, drops expired or clicked ones, and schedules the repaints that animate them.
pub fn show(ctx: &egui::Context, toasts: &mut Vec<Toast>, bottom_inset: f32) {
    toasts.retain(|t| t.at.elapsed() < LIFETIME);
    if toasts.is_empty() {
        return;
    }
    let dark = ctx.global_style().visuals.dark_mode;
    let screen = ctx.content_rect();
    let mut y = screen.bottom() - bottom_inset;
    let mut dismiss = None;
    for t in toasts.iter().rev() {
        // Slide up + fade in over 200ms, fade out over the last 300ms.
        let age = t.at.elapsed().as_secs_f32();
        let left = LIFETIME.as_secs_f32() - age;
        let alpha = (age / 0.2).min(1.0).min(left / 0.3).clamp(0.0, 1.0);
        let slide = (1.0 - (age / 0.2).min(1.0)) * 8.0;
        let area = egui::Area::new(egui::Id::unique(("toast", t.id)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(egui::pos2(screen.right() - 18.0, y + slide))
            .interactable(true);
        let resp = area.show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::new()
                .fill(crate::theme::elevated(dark))
                .stroke(egui::Stroke::new(1.0, crate::theme::border(dark)))
                .corner_radius(10.0)
                .shadow(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 40 }) })
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.horizontal(|ui| {
                        let c = if t.ok { crate::theme::sys::green(dark) } else { crate::theme::sys::red(dark) };
                        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, c);
                        ui.add(egui::Label::new(RichText::new(&t.text).size(12.5)).truncate());
                    });
                })
                .response
        });
        if resp.response.interact(egui::Sense::click()).clicked() {
            dismiss = Some(t.id);
        }
        y -= resp.response.rect.height() + 8.0;
    }
    if let Some(id) = dismiss {
        toasts.retain(|t| t.id != id);
    }
    ctx.request_repaint_after(Duration::from_millis(16));
}
