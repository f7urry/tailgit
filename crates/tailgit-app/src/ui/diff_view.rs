//! Text diff viewer: unified or side-by-side. Working tree diffs in the unified
//! view act as a staging area: each change block has Stage / Unstage / Rollback
//! actions, and single lines can be selected and staged on their own.

use eframe::egui::{self, Color32, FontId, RichText};
use git_core::content::{DiffLine, Hunkish, LineTag, Source};
use git_core::partial::{LineKey, PartialKind};

use crate::ops::Op;
use crate::repo::DiffView;
use crate::ui::conflicts::syntax::{self, Lang, Palette};
use crate::ui::dialogs::{self, Dialog};

/// Paints one line of code with syntax colors, vertically centered on `left_center`.
fn paint_code(p: &egui::Painter, left_center: egui::Pos2, text: &str, lang: Lang, pal: &Palette, font: &FontId) {
    let line_h = p.fonts_mut(|f| f.row_height(font));
    let g = p.layout_job(syntax::job(&text.replace('\t', "    "), lang, pal, font, line_h));
    p.galley(left_center - egui::vec2(0.0, g.size().y / 2.0), g, pal.text);
}

/// Width of the longest of `lines` as `paint_code` draws them.
fn longest_width<'a>(ui: &egui::Ui, font: &FontId, lines: impl Iterator<Item = &'a str>) -> f32 {
    let chars = lines.map(|l| l.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>()).max().unwrap_or(0);
    chars as f32 * ui.fonts_mut(|f| f.glyph_width(font, 'M'))
}

/// Width of the change marker strip right of the vertical scrollbar.
const LANE_W: f32 = 8.0;

/// Takes the rest of `ui`: a child for the code, and the marker strip at its right edge.
fn split_lane(ui: &mut egui::Ui) -> (egui::Ui, egui::Rect) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, egui::Sense::hover());
    let split = area.right() - LANE_W;
    let code = ui.new_child(egui::UiBuilder::new().max_rect(area.with_max_x(split)));
    (code, area.with_min_x(split))
}

fn lane_target_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("change_lane_target")
}

/// Scroll offset picked on the marker strip in the last frame.
fn lane_target(ui: &egui::Ui) -> Option<f32> {
    ui.data_mut(|d| d.remove_temp(lane_target_id(ui)))
}

/// Groups neighbouring rows of the same color into `(first row, end row, color)`.
fn mark_runs(rows: impl Iterator<Item = Option<Color32>>) -> Vec<(usize, usize, Color32)> {
    let mut runs: Vec<(usize, usize, Color32)> = Vec::new();
    for (i, color) in rows.enumerate() {
        let Some(color) = color else { continue };
        match runs.last_mut() {
            Some((_, end, c)) if *end == i && *c == color => *end = i + 1,
            _ => runs.push((i, i + 1, color)),
        }
    }
    runs
}

/// Marks where the changes are along the scrollbar; a click or drag scrolls there.
fn change_lane(
    ui: &egui::Ui,
    lane: egui::Rect,
    scroll: egui::scroll_area::ScrollAreaOutput<()>,
    row_h: f32,
    rows: impl ExactSizeIterator<Item = Option<Color32>>,
) {
    // Level with the scrollbar track, which ends above the horizontal bar.
    let view_h = scroll.inner_rect.height();
    let lane = egui::Rect::from_min_size(lane.min, egui::vec2(lane.width(), view_h));
    let total = (rows.len() as f32 * row_h).max(view_h).max(1.0);
    let y = |row: usize| lane.top() + row as f32 * row_h / total * view_h;
    let p = ui.painter_at(lane);
    for (first, end, color) in mark_runs(rows) {
        // Keep single lines visible in long files, also at the very end.
        let h = (y(end) - y(first)).max(3.0);
        let top = y(first).min(lane.bottom() - h);
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(lane.left() + 1.0, top), egui::vec2(LANE_W - 2.0, h)), 1.0, color);
    }
    let resp = ui.interact(lane, scroll.id.with("change_lane"), egui::Sense::click_and_drag());
    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) {
        let target = (pos.y - lane.top()) / view_h.max(1.0) * total - view_h / 2.0;
        // Applied by `lane_target` when the scroll area is built next frame.
        ui.data_mut(|d| d.insert_temp(lane_target_id(ui), target.clamp(0.0, total - view_h)));
        ui.ctx().request_repaint();
    }
}

/// Space kept after the longest line.
const END_PAD: f32 = 16.0;

fn colors(dark: bool) -> (Color32, Color32, Color32) {
    use crate::theme::sys;
    let a = if dark { 0.22 } else { 0.14 };
    (sys::green(dark).gamma_multiply(a), sys::red(dark).gamma_multiply(a), sys::blue(dark).gamma_multiply(a))
}

/// Which partial actions a diff offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Staging {
    None,
    /// Index ↔ work tree: stage and roll back.
    Unstaged,
    /// Untracked file: stage only.
    Untracked,
    /// HEAD ↔ index: unstage.
    Staged,
}

fn staging_mode(d: &DiffView) -> Staging {
    let r = &d.request;
    if r.old_path != r.new_path {
        return Staging::None;
    }
    match (&r.old, &r.new) {
        (Source::Index, Source::WorkTree) => Staging::Unstaged,
        (Source::Empty, Source::WorkTree) => Staging::Untracked,
        (Source::Revision(h), Source::Index) if h == "HEAD" => Staging::Staged,
        (Source::Empty, Source::Index) => Staging::Staged,
        _ => Staging::None,
    }
}

fn line_key(line: &DiffLine) -> Option<LineKey> {
    match line.tag {
        LineTag::Equal => None,
        LineTag::Delete => line.old_no.map(|n| LineKey::Old(n - 1)),
        LineTag::Insert => line.new_no.map(|n| LineKey::New(n - 1)),
    }
}

pub enum DiffAction {
    Run(Op),
    Confirm(Dialog),
    OpenInEditor,
    /// Pick a commit to diff the shown file against.
    Compare,
}

/// What the header buttons need to know beyond the diff itself.
pub struct HeaderCtx {
    /// The shown file exists in the working tree.
    pub on_disk: bool,
    /// Shown inside the file editor, which has its own header: only the line selection buttons are drawn.
    pub embedded: bool,
}

pub struct DiffOutcome {
    /// False when the user closed the viewer.
    pub keep: bool,
    pub action: Option<DiffAction>,
}

pub fn show(ui: &mut egui::Ui, diff: &mut DiffView, side_by_side: &mut bool, closable: bool, header: &HeaderCtx) -> DiffOutcome {
    let mut out = DiffOutcome { keep: true, action: None };
    let mode = staging_mode(diff);
    let partial_ok = mode != Staging::None
        && matches!(&diff.data, Some(Ok(d)) if d.new_bytes.is_some() && !d.diff.binary && !d.diff.too_large);
    let mut request: Option<(PartialKind, Vec<LineKey>)> = None;

    let mut buttons = |ui: &mut egui::Ui, diff: &mut DiffView| {
        if closable && ui.button("\u{f00d}").on_hover_text("Close diff").clicked() {
            out.keep = false;
        }
        if !header.embedded {
            ui.toggle_value(side_by_side, "Side-by-side");
            if ui.button("Compare with Other Commit…").clicked() {
                out.action = Some(DiffAction::Compare);
            }
            if ui.add_enabled(header.on_disk, egui::Button::new("Open in Editor")).clicked() {
                out.action = Some(DiffAction::OpenInEditor);
            }
        }
        if partial_ok && !diff.selected.is_empty() {
            if !header.embedded {
                ui.separator();
            }
            let n = diff.selected.len();
            if ui.button("Clear").on_hover_text("Clear the line selection").clicked() {
                diff.selected.clear();
            }
            let keys: Vec<LineKey> = diff.selected.iter().copied().collect();
            if mode == Staging::Unstaged && ui.button(format!("Rollback {n} line(s)…")).clicked() {
                request = Some((PartialKind::Rollback, keys.clone()));
            }
            match mode {
                Staging::Staged => {
                    if ui.button(format!("Unstage {n} line(s)")).clicked() {
                        request = Some((PartialKind::Unstage, keys));
                    }
                }
                _ => {
                    if ui.button(format!("Stage {n} line(s)")).clicked() {
                        request = Some((PartialKind::Stage, keys));
                    }
                }
            }
        }
    };
    // Nothing in the header may be wider than the panel, or it pushes the diff
    // and its vertical scrollbar past the window edge.
    // Width taken by the change labels and buttons when they share the title row.
    let fixed = if partial_ok && !diff.selected.is_empty() { 1100.0 } else { 760.0 };
    let one_row = !header.embedded && ui.available_width() >= fixed + 100.0;
    let button_row = egui::Layout::right_to_left(egui::Align::Center);
    if !header.embedded {
        ui.horizontal(|ui| {
            ui.scope(|ui| {
                // Leave room for the labels after the title, and for the buttons.
                let reserved = if one_row { fixed } else { 240.0 };
                ui.set_max_width((ui.available_width() - reserved).max(60.0));
                ui.add(egui::Label::new(RichText::new(&diff.request.title).strong()).truncate());
            });
            if diff.request.old_path != diff.request.new_path && one_row {
                ui.weak(format!("(renamed from {})", diff.request.old_path));
            }
            if let Some(Ok(d)) = &diff.data {
                ui.weak(format!("{} → {}", d.old_label, d.new_label));
                ui.label(RichText::new(format!("+{}", d.diff.added)).color(crate::theme::sys::green(ui.visuals().dark_mode)));
                ui.label(RichText::new(format!("-{}", d.diff.removed)).color(crate::theme::sys::red(ui.visuals().dark_mode)));
            }
            if one_row {
                ui.with_layout(button_row, |ui| buttons(ui, diff));
            }
        });
    }
    let has_buttons = !header.embedded || (partial_ok && !diff.selected.is_empty());
    if !one_row && has_buttons {
        let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, button_row.with_main_wrap(true), |ui| buttons(ui, diff));
    }
    if has_buttons {
        ui.separator();
    }
    let data = match &diff.data {
        None => {
            ui.spinner();
            return out;
        }
        Some(Err(e)) => {
            ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
            return out;
        }
        Some(Ok(d)) => &d.diff,
    };
    if data.binary {
        ui.weak(if data.identical { "Binary files are identical" } else { "Binary files differ" });
        return out;
    }
    if data.too_large {
        ui.weak("File is too large to diff");
        return out;
    }
    if data.identical {
        ui.weak("Contents are identical");
        return out;
    }
    let (add_bg, del_bg, mod_bg) = colors(ui.visuals().dark_mode);
    let (mark_add, mark_del, mark_mod) = {
        use crate::theme::sys;
        let dark = ui.visuals().dark_mode;
        (sys::green(dark), sys::red(dark), sys::blue(dark))
    };
    let marks = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::NULL.with(super::settings_window::DIFF_MARKS)).unwrap_or(true));
    let font = super::settings_window::editor_font(ui.ctx());
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    // Line number columns, wide enough for the chosen size.
    let sbs_gutter = char_w * 6.0 + 2.0;
    let unified_gutter = char_w * 13.0 + 6.0;
    let row_h = (ui.fonts_mut(|f| f.row_height(&font)) + 3.0).max(18.0);
    // Code area uses the editor scheme (Settings › Editor Theme & Color Scheme).
    let pal = syntax::palette(ui.visuals().dark_mode);
    let lang = Lang::from_path(&diff.request.new_path);
    let weak = pal.lineno;

    // A floating bar only shows on hover; long lines need a visible one.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    // The handle takes the button fill, which matches the track in some themes.
    let text = ui.visuals().text_color();
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.bg_fill = text.gamma_multiply(0.3);
    w.hovered.bg_fill = text.gamma_multiply(0.45);
    w.active.bg_fill = text.gamma_multiply(0.6);

    if *side_by_side {
        if partial_ok {
            let hint = RichText::new("Switch off Side-by-side to stage single changes or lines.").weak();
            ui.add(egui::Label::new(hint).truncate());
        }
        let rows = &data.side_by_side;
        let text_w = longest_width(
            ui,
            &font,
            rows.iter().flat_map(|r| [&r.left, &r.right]).flatten().map(|(_, text)| text.as_str()),
        );
        ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, pal.bg);
        let view_left = ui.available_rect_before_wrap().left();
        // `show_rows` reads the row spacing from this ui, not the one inside.
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut code_ui, lane) = split_lane(ui);
        let mut area = egui::ScrollArea::both().id_salt("diff_sbs").auto_shrink([false, false]);
        if let Some(y) = lane_target(ui) {
            area = area.vertical_scroll_offset(y);
        }
        let scroll = area
            .show_rows(&mut code_ui, row_h, rows.len(), |ui, range| {
                let view_w = ui.available_width();
                let half = view_w / 2.0;
                // Both columns stay put; the scroll offset only moves their code.
                let overflow = (sbs_gutter + text_w + END_PAD - half).max(0.0);
                for row in &rows[range] {
                    let (full, _) = ui.allocate_exact_size(egui::vec2(view_w + overflow, row_h), egui::Sense::hover());
                    let offset = view_left - full.left();
                    for (i, (side, bg)) in [(&row.left, del_bg), (&row.right, add_bg)].into_iter().enumerate() {
                        let min = egui::pos2(view_left + i as f32 * half, full.top());
                        let rect = egui::Rect::from_min_size(min, egui::vec2(half, row_h));
                        let p = ui.painter_at(rect);
                        match side {
                            Some((no, text)) => {
                                if row.changed {
                                    let fill = if row.left.is_some() && row.right.is_some() { mod_bg } else { bg };
                                    p.rect_filled(rect, 0.0, fill);
                                }
                                p.text(rect.left_center(), egui::Align2::LEFT_CENTER, format!("{no:>5} "), font.clone(), weak);
                                let code = ui.painter_at(rect.with_min_x(rect.left() + sbs_gutter));
                                let at = rect.left_center() + egui::vec2(sbs_gutter - offset, 0.0);
                                paint_code(&code, at, text, lang, &pal, &font);
                            }
                            None => {
                                p.rect_filled(rect, 0.0, pal.fold);
                            }
                        }
                    }
                }
            });
        let marks = rows.iter().map(|r| match (r.changed, &r.left, &r.right) {
            (false, ..) => None,
            (_, Some(_), Some(_)) => Some(mark_mod),
            (_, Some(_), None) => Some(mark_del),
            _ => Some(mark_add),
        });
        change_lane(ui, lane, scroll, row_h, marks);
    } else {
        // Flatten hunks for virtual scrolling; each contiguous run of changed
        // lines (a "change") gets a header row carrying its actions.
        enum L<'a> {
            Line(&'a DiffLine),
            Skip(usize),
            Header(usize),
        }
        let mut flat: Vec<L> = Vec::new();
        let mut blocks: Vec<Vec<LineKey>> = Vec::new();
        for h in &data.unified {
            match h {
                Hunkish::Skip(n) => flat.push(L::Skip(*n)),
                Hunkish::Lines(lines) => {
                    let mut in_block = false;
                    for line in lines {
                        match line_key(line) {
                            Some(k) => {
                                if !in_block && partial_ok {
                                    flat.push(L::Header(blocks.len()));
                                    blocks.push(Vec::new());
                                }
                                if let Some(b) = blocks.last_mut().filter(|_| partial_ok) {
                                    b.push(k);
                                }
                                in_block = true;
                            }
                            None => in_block = false,
                        }
                        flat.push(L::Line(line));
                    }
                }
            }
        }
        let accent = pal.link;
        ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, pal.bg);
        let sel_bg = ui.visuals().selection.bg_fill.gamma_multiply(0.55);
        let mut toggle: Vec<LineKey> = Vec::new();
        let mut toggle_block: Option<usize> = None;
        let text_w = longest_width(
            ui,
            &font,
            flat.iter().filter_map(|l| match l {
                L::Line(line) => Some(line.text.as_str()),
                _ => None,
            }),
        );
        let view_left = ui.available_rect_before_wrap().left();
        // `show_rows` reads the row spacing from this ui, not the one inside.
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut code_ui, lane) = split_lane(ui);
        let mut area = egui::ScrollArea::both().id_salt("diff_unified").auto_shrink([false, false]);
        if let Some(y) = lane_target(ui) {
            area = area.vertical_scroll_offset(y);
        }
        let new_line = |l: &L| match l {
            L::Line(line) => line.new_no,
            _ => None,
        };
        if std::mem::take(&mut diff.restore) {
            // Rows of removed lines and actions shift the diff against the file's own lines.
            let line = diff.top_line.floor() as usize + 1;
            let row = flat.iter().position(|l| new_line(l).is_some_and(|n| n >= line)).unwrap_or(0);
            let max = (flat.len() as f32 * row_h - code_ui.available_height()).max(0.0);
            area = area.vertical_scroll_offset(((row as f32 + diff.top_line.fract()) * row_h).min(max));
        }
        let scroll = area
            .show_rows(&mut code_ui, row_h, flat.len(), |ui, range| {
                let view_w = ui.available_width();
                let overflow = (unified_gutter + text_w + END_PAD - view_w).max(0.0);
                for (i, item) in flat[range.clone()].iter().enumerate() {
                    let row = range.start + i;
                    let sense = match item {
                        L::Line(l) if partial_ok && l.tag != LineTag::Equal => egui::Sense::click(),
                        _ => egui::Sense::hover(),
                    };
                    let (full, resp) = ui.allocate_exact_size(egui::vec2(view_w + overflow, row_h), sense);
                    // Backgrounds, numbers and links stay put; only the code scrolls.
                    let offset = view_left - full.left();
                    let rect = egui::Rect::from_min_size(egui::pos2(view_left, full.top()), egui::vec2(view_w, row_h));
                    let p = ui.painter_at(rect);
                    match item {
                        L::Skip(n) => {
                            p.rect_filled(rect, 0.0, pal.fold);
                            p.text(
                                rect.left_center() + egui::vec2(8.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                format!("⋯ {n} unchanged line(s)"),
                                font.clone(),
                                weak,
                            );
                        }
                        L::Header(b) => {
                            let keys = &blocks[*b];
                            p.rect_filled(rect, 0.0, pal.fold);
                            let all_selected = keys.iter().all(|k| diff.selected.contains(k));
                            let mut x = rect.left() + 8.0;
                            let mut link = |label: &str, tip: &str| -> bool {
                                let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), accent);
                                let r = egui::Rect::from_min_size(
                                    egui::pos2(x, rect.top()),
                                    egui::vec2(galley.size().x + 4.0, row_h),
                                );
                                let resp = ui
                                    .interact(r, ui.scope_id().with(("hunk", row, label)), egui::Sense::click())
                                    .on_hover_text(tip);
                                if resp.hovered() {
                                    p.rect_filled(r, 3.0, pal.hover);
                                }
                                p.galley(egui::pos2(x + 2.0, rect.center().y - galley.size().y / 2.0), galley, accent);
                                x = r.right() + 10.0;
                                resp.clicked()
                            };
                            match mode {
                                Staging::Staged => {
                                    if link("\u{f056} Unstage", "Move this change out of the index") {
                                        request = Some((PartialKind::Unstage, keys.clone()));
                                    }
                                }
                                _ => {
                                    if link("\u{f055} Stage", "Stage this change") {
                                        request = Some((PartialKind::Stage, keys.clone()));
                                    }
                                }
                            }
                            if mode == Staging::Unstaged && link("\u{f0e2} Rollback…", "Discard this change from the working tree") {
                                request = Some((PartialKind::Rollback, keys.clone()));
                            }
                            let sel_label = if all_selected { "Deselect" } else { "Select lines" };
                            if link(sel_label, "Select the lines of this change, then stage part of them") {
                                toggle_block = Some(*b);
                            }
                            p.text(
                                egui::pos2(x, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                format!("{} line(s)", keys.len()),
                                font.clone(),
                                weak,
                            );
                        }
                        L::Line(line) => {
                            let (bg, sign) = match line.tag {
                                LineTag::Equal => (None, ' '),
                                LineTag::Delete => (Some(del_bg), '-'),
                                LineTag::Insert => (Some(add_bg), '+'),
                            };
                            if let Some(bg) = bg {
                                p.rect_filled(rect, 0.0, bg);
                            }
                            let key = line_key(line);
                            let selected = key.is_some_and(|k| diff.selected.contains(&k));
                            if selected {
                                p.rect_filled(rect, 0.0, sel_bg);
                                p.rect_filled(
                                    egui::Rect::from_min_size(rect.min, egui::vec2(3.0, row_h)),
                                    0.0,
                                    accent,
                                );
                            }
                            if resp.hovered() && partial_ok {
                                p.rect_stroke(rect, 0.0, (1.0, accent.gamma_multiply(0.5)), egui::StrokeKind::Inside);
                            }
                            if resp.clicked() {
                                toggle.extend(key);
                            }
                            let no = |n: Option<usize>| n.map(|n| format!("{n:>5}")).unwrap_or_else(|| "     ".into());
                            p.text(
                                rect.left_center() + egui::vec2(4.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                format!("{} {} {}", no(line.old_no), no(line.new_no), if marks { sign } else { ' ' }),
                                font.clone(),
                                weak,
                            );
                            let code = ui.painter_at(rect.with_min_x(rect.left() + unified_gutter));
                            let at = rect.left_center() + egui::vec2(unified_gutter - offset, 0.0);
                            paint_code(&code, at, &line.text, lang, &pal, &font);
                        }
                    }
                }
            });
        let lane_marks = flat.iter().map(|l| match l {
            L::Line(line) => match line.tag {
                LineTag::Equal => None,
                LineTag::Delete => Some(mark_del),
                LineTag::Insert => Some(mark_add),
            },
            _ => None,
        });
        let top = scroll.state.clamped_offset().y / row_h;
        let first = top as usize;
        if let Some((i, n)) = flat.iter().enumerate().skip(first).find_map(|(i, l)| Some((i, new_line(l)?))) {
            diff.top_line = (n - 1) as f32 + if i == first { top.fract() } else { 0.0 };
        }
        change_lane(ui, lane, scroll, row_h, lane_marks);
        for k in toggle {
            if !diff.selected.remove(&k) {
                diff.selected.insert(k);
            }
        }
        if let Some(b) = toggle_block {
            let keys = &blocks[b];
            if keys.iter().all(|k| diff.selected.contains(k)) {
                keys.iter().for_each(|k| {
                    diff.selected.remove(k);
                });
            } else {
                diff.selected.extend(keys.iter().copied());
            }
        }
    }

    if let (Some((kind, keys)), Some(Ok(d))) = (request, &diff.data) {
        let path = diff.request.new_path.clone();
        let n = keys.len();
        let op = Op::PartialLines {
            kind,
            path: path.clone(),
            keys,
            old: d.old_bytes.clone(),
            new: d.new_bytes.clone(),
        };
        out.action = Some(if kind == PartialKind::Rollback {
            DiffAction::Confirm(
                dialogs::confirm(
                    "Rollback Lines",
                    format!("Discard {n} changed line(s) in '{path}' from the working tree? This cannot be undone."),
                    op,
                    true,
                )
                .expect("dialog"),
            )
        } else {
            DiffAction::Run(op)
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_group_neighbouring_rows_of_one_color() {
        let (r, g) = (Some(Color32::RED), Some(Color32::GREEN));
        let runs = mark_runs([None, r, r, g, None, g].into_iter());
        assert_eq!(runs, vec![(1, 3, Color32::RED), (3, 4, Color32::GREEN), (5, 6, Color32::GREEN)]);
    }
}
