//! Live mock of the log rows used by the Settings window.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

use super::paint::{label_groups, label_lines, paint_pills, paint_subject_and_labels};
use super::{LABEL_LINE_H, ROW_H};
use crate::settings::LabelPrefs;

/// Small mock of the log rows for the Settings window, so label options can be judged live.
pub fn label_preview(ui: &mut egui::Ui, prefs: LabelPrefs) {
    use git_core::refs::{RefKind, RefLabel};
    let dark = ui.visuals().dark_mode;
    let lbl = |kind, name: &str, is_current| RefLabel { kind, name: name.into(), is_current };
    let rows: [(&str, Vec<RefLabel>); 3] = [
        (
            "[PROJ-101] Add version history",
            vec![
                lbl(RefKind::LocalBranch, "feat/release-2.9", true),
                lbl(RefKind::RemoteBranch, "origin/feat/release-2.9", false),
                lbl(RefKind::Tag, "v2.9.3", false),
            ],
        ),
        ("fix: wrong version in import", vec![lbl(RefKind::LocalBranch, "bugfix/import", false), lbl(RefKind::Tag, "v2.9.2", false)]),
        ("Update README", vec![]),
    ];
    // Label columns at the right edge: 1 Branches / Refs, 5 Tags.
    let cols: Vec<usize> = [1, 5].into_iter().filter(|&k| prefs.branch_col() == Some(k) || prefs.tag_col() == Some(k)).collect();
    let col_w = if cols.len() > 1 { 110.0 } else { 150.0 };
    let width = ui.available_width().min(300.0);
    let groups: Vec<_> = rows.iter().map(|(_, l)| label_groups(l, prefs)).collect();
    let heights: Vec<f32> = groups
        .iter()
        .map(|g| {
            let (t, b) = label_lines(g);
            ROW_H + LABEL_LINE_H * (t as u8 + b as u8) as f32
        })
        .collect();
    let total: f32 = heights.iter().sum();
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, total), Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 6.0, ui.visuals().extreme_bg_color);
    painter.rect_stroke(area, 6.0, Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let mut top = area.top();
    for (i, (((subject, _), g), h)) in rows.iter().zip(&groups).zip(&heights).enumerate() {
        let cy = top + if label_lines(g).0 { LABEL_LINE_H } else { 0.0 } + ROW_H / 2.0;
        let nx = area.left() + 14.0;
        if i > 0 {
            painter.line_segment([Pos2::new(nx, top), Pos2::new(nx, cy)], Stroke::new(1.5, Color32::from_gray(150)));
        }
        if i + 1 < rows.len() {
            painter.line_segment([Pos2::new(nx, cy), Pos2::new(nx, top + h)], Stroke::new(1.5, Color32::from_gray(150)));
        }
        painter.circle_filled(Pos2::new(nx, cy), 5.0, crate::theme::sys::blue(dark));
        painter.circle_stroke(Pos2::new(nx, cy), 5.0, Stroke::new(1.5, Color32::from_gray(60)));
        let cols_w = col_w * cols.len() as f32;
        let sub_rect = Rect::from_min_max(Pos2::new(area.left() + 28.0, top), Pos2::new(area.right() - cols_w - 4.0, top + h));
        paint_subject_and_labels(&ui.painter_at(sub_rect), sub_rect.left(), top, cy, subject, text, true, g, dark);
        for (n, &k) in cols.iter().enumerate() {
            let left = area.right() - cols_w + col_w * n as f32;
            let col = Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + col_w - 4.0, top + h));
            let cp = ui.painter_at(col);
            let mut x = col.left();
            for (grp, at) in g.iter().zip([prefs.branch_col(), prefs.tag_col()]) {
                if at == Some(k) {
                    x = paint_pills(&cp, x, cy, grp.labels, grp.style, dark, text, weak).0;
                }
            }
        }
        top += h;
    }
}
