//! Painter helpers: commit graph, subject text and ref pills.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use log_graph::{LineEnd, RowPrint};

use super::{LABEL_LINE_H, LANE_W, ROW_H};
use crate::settings::{LabelPosition, LabelPrefs, LabelStyle, TagStyle};
use git_core::refs::{RefKind, RefLabel};

/// Subject text; a conventional-commit prefix (`fix:`, `feat(x):`) is drawn bold.
fn paint_subject(p: &egui::Painter, pos: Pos2, subject: &str, color: Color32, bold_prefix: bool) -> f32 {
    let prefix_len = subject
        .find(": ")
        .filter(|&i| i <= 24 && subject[..i].chars().all(|c| c.is_alphanumeric() || "()-_!/".contains(c)))
        .map(|i| i + 1);
    let font = FontId::proportional(13.5);
    let mut job = egui::text::LayoutJob::default();
    match prefix_len {
        Some(n) if bold_prefix => {
            // Faux bold: the system font is loaded as a single weight.
            job.append(&subject[..n], 0.0, egui::TextFormat::simple(font.clone(), color));
            job.append(&subject[n..], 0.0, egui::TextFormat::simple(font, color));
            let g = p.layout_job(job);
            let w = g.size().x + 0.5;
            let top = Pos2::new(pos.x, pos.y - g.size().y / 2.0);
            // Overdraw the prefix with a 0.5px offset to embolden it.
            let prefix = p.layout_no_wrap(subject[..n].to_string(), FontId::proportional(13.5), color);
            p.galley(top, g, color);
            p.galley(top + Vec2::new(0.5, 0.0), prefix, color);
            w
        }
        _ => p.text(pos, Align2::LEFT_CENTER, subject, font, color).width(),
    }
}

fn lane_x(rect: Rect, lane: usize) -> f32 {
    rect.left() + 4.0 + LANE_W * (lane as f32 + 0.5)
}

/// Paints one graph row; returns the width used.
pub(super) fn paint_graph(painter: &egui::Painter, rect: Rect, mid: f32, rp: &RowPrint, is_head: bool, is_merge: bool, dark: bool) -> f32 {
    let palette = crate::theme::css::palette(dark);
    let color = |id: i32| {
        if id == 0 {
            palette.color("gray")
        } else {
            palette.color(&format!("graph-{}", (id.unsigned_abs() - 1) % 8 + 1))
        }
    };
    let mut max_lane = rp.lanes.max(1) - 1;
    for l in &rp.lines {
        max_lane = max_lane.max(l.from_lane).max(l.to_lane);
        let x0 = lane_x(rect, l.from_lane);
        let stroke = Stroke::new(1.5, color(l.color));
        let edge_y = if l.up { rect.top() } else { rect.bottom() };
        match l.end {
            LineEnd::Normal => {
                let x1 = (x0 + lane_x(rect, l.to_lane)) / 2.0;
                painter.line_segment([Pos2::new(x0, mid), Pos2::new(x1, edge_y)], stroke);
            }
            LineEnd::Arrow => {
                // Long edge continues off-row: arrow pointing along the edge.
                let tip_y = if l.up { rect.top() + 3.0 } else { rect.bottom() - 3.0 };
                painter.line_segment([Pos2::new(x0, mid), Pos2::new(x0, tip_y)], stroke);
                let dy = if l.up { 4.0 } else { -4.0 };
                painter.line_segment([Pos2::new(x0, tip_y), Pos2::new(x0 - 3.0, tip_y + dy)], stroke);
                painter.line_segment([Pos2::new(x0, tip_y), Pos2::new(x0 + 3.0, tip_y + dy)], stroke);
            }
            LineEnd::Dangling => {
                let y = mid + (rect.bottom() - mid) * 0.6;
                painter.line_segment([Pos2::new(x0, mid), Pos2::new(x0, y)], Stroke::new(1.2, color(l.color).gamma_multiply(0.6)));
            }
        }
    }
    let center = Pos2::new(lane_x(rect, rp.node_lane), mid);
    let nc = color(rp.node_color);
    let outline = Color32::from_rgb(
        (nc.r() as f32 * 0.45) as u8,
        (nc.g() as f32 * 0.45) as u8,
        (nc.b() as f32 * 0.45) as u8,
    );
    if is_merge {
        // Merge commit: slightly larger node with a chevron.
        painter.circle_filled(center, 6.0, nc);
        painter.circle_stroke(center, 6.0, Stroke::new(1.5, outline));
        let s = Stroke::new(1.4, Color32::WHITE);
        painter.line_segment([center + Vec2::new(-2.5, -0.8), center + Vec2::new(0.0, 1.8)], s);
        painter.line_segment([center + Vec2::new(0.0, 1.8), center + Vec2::new(2.5, -0.8)], s);
    } else {
        painter.circle_filled(center, 5.0, nc);
        painter.circle_stroke(center, 5.0, Stroke::new(1.5, outline));
    }
    if is_head {
        painter.circle_stroke(center, 8.0, Stroke::new(1.2, nc));
    }
    8.0 + LANE_W * (max_lane as f32 + 1.0)
}

/// How one group of ref labels is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PillStyle {
    Pill(LabelStyle),
    /// A single tag icon for the whole group (names shown on hover).
    Icon,
}

impl From<LabelStyle> for PillStyle {
    fn from(s: LabelStyle) -> Self {
        PillStyle::Pill(s)
    }
}

impl From<TagStyle> for PillStyle {
    fn from(s: TagStyle) -> Self {
        match s {
            TagStyle::Colorful => PillStyle::Pill(LabelStyle::Colorful),
            TagStyle::Accent => PillStyle::Pill(LabelStyle::Accent),
            TagStyle::Border => PillStyle::Pill(LabelStyle::Border),
            TagStyle::Icon => PillStyle::Icon,
        }
    }
}

/// One group of ref labels (branches or tags) with its own placement and look.
#[derive(Clone, Copy)]
pub(super) struct LabelGroup<'a> {
    pub labels: &'a [RefLabel],
    pub pos: LabelPosition,
    pub style: PillStyle,
}

/// Splits a commit's labels into (branches, tags); tags always sort last (see `labels_by_commit`).
pub(super) fn split_labels(labels: &[RefLabel]) -> (&[RefLabel], &[RefLabel]) {
    labels.split_at(labels.partition_point(|l| l.kind != RefKind::Tag))
}

/// Branch and tag groups for a commit's labels; a hidden group gets no labels.
pub(super) fn label_groups(labels: &[RefLabel], prefs: LabelPrefs) -> [LabelGroup<'_>; 2] {
    let (branches, tags) = split_labels(labels);
    let group = |labels, pos: LabelPosition, style: PillStyle| LabelGroup {
        labels: if pos == LabelPosition::Hidden { &[] } else { labels },
        pos,
        style,
    };
    [group(branches, prefs.branch_pos, prefs.branch_style.into()), group(tags, prefs.tag_pos, prefs.tag_style.into())]
}

/// Whether the groups need a pill line above and / or below the subject.
pub(super) fn label_lines(groups: &[LabelGroup]) -> (bool, bool) {
    let has = |pos| groups.iter().any(|g| g.pos == pos && !g.labels.is_empty());
    (has(LabelPosition::Top), has(LabelPosition::Bottom))
}

/// Draws up to four pills starting at `x`, vertically centred on `cy`, then "+n"; returns the end x
/// and, for the icon style, the icon's rect (for its tooltip).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_pills(
    p: &egui::Painter,
    mut x: f32,
    cy: f32,
    labels: &[RefLabel],
    style: PillStyle,
    dark: bool,
    text: Color32,
    weak: Color32,
) -> (f32, Option<Rect>) {
    let style = match style {
        _ if labels.is_empty() => return (x, None),
        PillStyle::Icon => return paint_tag_icon(p, x, cy, labels.len(), dark, weak),
        PillStyle::Pill(s) => s,
    };
    for (k, label) in labels.iter().enumerate() {
        if k == 4 {
            let g = p.layout_no_wrap(format!("+{}", labels.len() - 4), FontId::proportional(11.5), weak);
            let w = g.size().x;
            p.galley(Pos2::new(x, cy - g.size().y / 2.0), g, weak);
            return (x + w, None);
        }
        x += paint_pill(p, Pos2::new(x, cy), label, dark, style, text) + 6.0;
    }
    (x, None)
}

/// Compact tag icon (with the count when there are several tags); returns the end x and its rect.
fn paint_tag_icon(p: &egui::Painter, x: f32, cy: f32, count: usize, dark: bool, weak: Color32) -> (f32, Option<Rect>) {
    let c = crate::theme::sys::yellow(dark);
    let icon = p.layout_no_wrap("\u{f02b}".to_string(), FontId::proportional(12.0), c);
    let mut w = icon.size().x;
    p.galley(Pos2::new(x, cy - icon.size().y / 2.0), icon, c);
    if count > 1 {
        let n = p.layout_no_wrap(count.to_string(), FontId::proportional(11.0), weak);
        p.galley(Pos2::new(x + w + 2.0, cy - n.size().y / 2.0), n.clone(), weak);
        w += 2.0 + n.size().x;
    }
    let r = Rect::from_min_max(Pos2::new(x - 3.0, cy - 9.0), Pos2::new(x + w + 3.0, cy + 9.0));
    (x + w + 6.0, Some(r))
}

/// Lays out the subject and the label groups for their placements (`Column` and `Hidden` draw nothing
/// here); returns the rect of a tag icon, if one was drawn.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_subject_and_labels(
    p: &egui::Painter,
    x: f32,
    row_top: f32,
    cy: f32,
    subject: &str,
    text: Color32,
    bold: bool,
    groups: &[LabelGroup],
    dark: bool,
) -> Option<Rect> {
    let weak = p.ctx().global_style().visuals.weak_text_color();
    let mut icon = None;
    let mut draw_line = |pos: LabelPosition, mut x: f32, y: f32| {
        for g in groups.iter().filter(|g| g.pos == pos) {
            let (end, r) = paint_pills(p, x, y, g.labels, g.style, dark, text, weak);
            x = end;
            icon = icon.or(r);
        }
        x
    };
    draw_line(LabelPosition::Top, x, row_top + LABEL_LINE_H / 2.0 + 2.0);
    draw_line(LabelPosition::Bottom, x, cy + ROW_H / 2.0 - 3.0 + LABEL_LINE_H / 2.0);
    let left = draw_line(LabelPosition::Left, x, cy);
    let sx = if left > x { left + 4.0 } else { x };
    let w = paint_subject(p, Pos2::new(sx, cy), subject, text, bold);
    draw_line(LabelPosition::Right, sx + w + 10.0, cy);
    icon
}

/// A ref pill centred vertically on `pos` (left edge at `pos.x`); returns its width.
fn paint_pill(p: &egui::Painter, pos: Pos2, label: &RefLabel, dark: bool, style: LabelStyle, text_color: Color32) -> f32 {
    use crate::theme::sys;
    let palette = [
        sys::blue(dark),
        sys::green(dark),
        sys::purple(dark),
        sys::teal(dark),
        sys::indigo(dark),
        sys::red(dark),
        sys::orange(dark),
    ];
    // Local `feat/x` and remote `origin/feat/x` share a colour.
    let key = match label.kind {
        RefKind::RemoteBranch => label.name.split_once('/').map_or(label.name.as_str(), |(_, rest)| rest),
        _ => label.name.as_str(),
    };
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let accent = sys::orange(dark);
    let base = match style {
        LabelStyle::Accent => accent,
        _ if label.kind == RefKind::Tag => sys::yellow(dark),
        _ => palette[(h % palette.len() as u64) as usize],
    };
    let remote = label.kind == RefKind::RemoteBranch;
    let text = if label.is_current {
        format!("\u{f00c} {}", label.name)
    } else if label.kind == RefKind::Tag {
        format!("\u{f02b} {}", label.name)
    } else {
        label.name.clone()
    };
    let (bg, fg, stroke) = match style {
        LabelStyle::Border => {
            let c = if label.is_current { accent } else { base };
            (Color32::TRANSPARENT, text_color, c)
        }
        _ if label.is_current => (accent, Color32::WHITE, accent),
        _ if remote => (base.gamma_multiply(0.14), base, base.gamma_multiply(0.8)),
        _ if label.kind == RefKind::Tag && style == LabelStyle::Colorful => (base, Color32::BLACK, base),
        _ => (base, Color32::WHITE, base),
    };
    let g = p.layout_no_wrap(text, FontId::proportional(12.0), fg);
    let size = g.size() + Vec2::new(14.0, 3.0);
    let r = Rect::from_min_size(Pos2::new(pos.x, pos.y - size.y / 2.0), size);
    p.rect_filled(r, 5.0, bg);
    p.rect_stroke(r, 5.0, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    p.galley(r.min + Vec2::new(7.0, 1.5), g, fg);
    size.x
}

/// Small green "↑" pill for a commit that is not on the upstream yet; returns its width.
pub(super) fn paint_unpushed(p: &egui::Painter, x: f32, cy: f32, dark: bool) -> f32 {
    let c = crate::theme::sys::green(dark);
    let g = p.layout_no_wrap("\u{2191}".to_string(), FontId::proportional(11.5), c);
    let size = Vec2::new(g.size().x + 10.0, 16.0);
    let r = Rect::from_min_size(Pos2::new(x, cy - size.y / 2.0), size);
    p.rect_filled(r, 5.0, c.gamma_multiply(0.18));
    p.galley(Pos2::new(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, c);
    size.x
}
