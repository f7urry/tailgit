//! The virtualized commit table: keyboard navigation, rows and action dispatch.

use eframe::egui::{self, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use git_core::log::Commit;
use git_core::refs::RefLabel;
use log_graph::RowPrint;

use super::columns::{col_layout, label_prefs};
use super::header::{header, Columns};
use super::menus::{multi_menu, row_menu};
use crate::ops::Op;
use crate::ui::dialogs::{self, Dialog};
use super::paint::{label_groups, label_lines, paint_graph, paint_pills, paint_subject_and_labels, paint_unpushed, split_labels};
use super::{RowAction, CELL_GAP, LABEL_LINE_H, ROW_H};
use crate::repo::RepoView;
use crate::settings::LabelPrefs;
use crate::ui::{format_time, paint_avatar};

pub fn table(ui: &mut egui::Ui, view: &mut RepoView) {
    if let Some(e) = &view.log.error {
        ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
    }
    let mut actions = Vec::new();
    let n = view.log.data.as_ref().map_or(0, |d| d.commits.len());
    if n > 0 {
        actions.extend(keyboard_action(ui, view, n));
    }
    let Some(data) = view.log.data.as_ref() else {
        ui.centered_and_justified(|ui| {
            ui.spinner();
        });
        return;
    };
    if n == 0 {
        let msg = if view.log.inputs.is_empty() { "No commits yet" } else { "No commits match the filter" };
        ui.centered_and_justified(|ui| {
            ui.weak(msg);
        });
        return;
    }

    let columns = header(ui);

    let label_prefs = label_prefs(ui.ctx());
    let labels_of = |hash: &String| data.labels.get(hash).filter(|l| !l.is_empty());
    // Rows with ref labels above / below the subject get extra lines for the pills, so heights vary.
    let offsets = row_offsets(&data.commits, |c| {
        let lines = labels_of(&c.hash).map_or((false, false), |l| label_lines(&label_groups(l, label_prefs)));
        ROW_H + LABEL_LINE_H * (lines.0 as u8 + lines.1 as u8) as f32
    });
    let total_h = offsets[n];

    let mut scroll = egui::ScrollArea::vertical().id_salt("log_scroll").auto_shrink([false, false]);
    // Pin the row to the top, retrying for a few frames until it really is first visible.
    let pin = view.log.scroll_top.map(|(t, tries)| (t.min(n - 1), tries));
    if let Some((t, _)) = pin {
        view.log.scroll_to = None;
        scroll = scroll.vertical_scroll_offset(offsets[t]);
    } else if let Some(t) = view.log.scroll_to.take() {
        let vis = &view.log.visible;
        if !(vis.start < t && t + 1 < vis.end) {
            let top = t.saturating_sub(vis.len().max(1) / 2);
            scroll = scroll.vertical_scroll_offset(offsets[top]);
        }
    }

    // The pane's branch when it is a local branch other than the checkout: menu actions
    // target it (checking it out first) instead of HEAD.
    let target = view
        .log
        .inputs
        .branch
        .as_deref()
        .and_then(|b| data.refs.local.iter().find(|l| l.name == b))
        .filter(|l| !l.is_current)
        .map(|l| (l.name.clone(), l.target.clone()));
    let head_hash = data.refs.head.hash().map(str::to_string);
    let ctx = RowCtx {
        tip_hash: target.as_ref().map(|t| t.1.clone()).or_else(|| head_hash.clone()),
        checkout_first: target.as_ref().map(|t| t.0.clone()),
        head_hash,
        current: target.map(|t| t.0).or_else(|| data.refs.head.branch_name().map(str::to_string)),
        repo_state: view.state,
        sel_commits: view.selected_rows().iter().map(|&r| &data.commits[r]).collect(),
        columns,
        label_prefs,
        dark: ui.visuals().dark_mode,
        unpushed: &data.unpushed,
        upstream: data.refs.current_branch().and_then(|b| b.upstream.clone()),
    };
    let multi = &view.log.multi;
    let mut visible = 0..0;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        scroll.show_viewport(ui, |ui, viewport| {
            let width = ui.available_width();
            let (area, _) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::hover());
            let first = offsets.partition_point(|&o| o <= viewport.min.y).saturating_sub(1).min(n - 1);
            let last = offsets.partition_point(|&o| o < viewport.max.y).min(n);
            visible = first..last;
            if let Some((t, _)) = pin {
                let r = Rect::from_min_size(area.min + Vec2::new(0.0, offsets[t]), Vec2::new(width, offsets[t + 1] - offsets[t]));
                ui.scroll_to_rect(r, Some(egui::Align::Min));
            }
            for i in first..last {
                let c = &data.commits[i];
                let rect = Rect::from_min_size(
                    area.min + Vec2::new(0.0, offsets[i]),
                    Vec2::new(width, offsets[i + 1] - offsets[i]),
                );
                let labels = labels_of(&c.hash).map(|l| l.as_slice()).unwrap_or(&[]);
                let is_sel = multi.contains(&c.hash);
                let graph = data.graph.row(i);
                row(ui, &ctx, &RowData { i, c, graph: &graph, rect, labels, is_sel }, &mut actions);
            }
        });
    });
    if let Some((t, tries)) = pin {
        // `visible.start` is the row at the viewport top (a partly hidden one counts).
        let done = visible.start == t || tries >= 6;
        view.log.scroll_top = if done { None } else { Some((t, tries + 1)) };
        ui.ctx().request_repaint();
    }
    view.log.visible = visible;

    for a in actions {
        match a {
            RowAction::Select(i) => view.select_row(i),
            RowAction::Toggle(i) => view.toggle_row(i),
            RowAction::Extend(i) => view.extend_to_row(i),
            RowAction::SelectAll => view.select_all_rows(),
            RowAction::Op(op) => view.run(op),
            RowAction::Dialog(d) => {
                view.dialog_branch = None;
                view.dialog = Some(d);
            }
            RowAction::OnBranch(branch, inner) => match *inner {
                RowAction::Op(op) => view.run(Op::OnBranch { branch, op: Box::new(op) }),
                RowAction::Dialog(d) => {
                    view.dialog_branch = Some(branch);
                    view.dialog = Some(d);
                }
                _ => {}
            },
            RowAction::Copy(s) => ui.ctx().copy_text(s),
            RowAction::EditMessage(hash) => {
                match git_core::ops::rebase_commits(&view.jobs.git, &hash) {
                    Ok(list) => {
                        let message = list.into_iter().find(|c| c.hash == hash).map(|c| c.message).unwrap_or_default();
                        view.dialog = Some(Dialog::EditMessage {
                            label: format!("{} {}", &hash[..hash.len().min(8)], message.lines().next().unwrap_or("")),
                            hash,
                            message,
                        });
                    }
                    Err(e) => view.notify(false, format!("Edit commit message: {e}")),
                }
            }
            RowAction::InteractiveRebase(hash) => match git_core::ops::rebase_commits(&view.jobs.git, &hash) {
                Ok(list) => view.dialog = Some(dialogs::rebase_dialog(&hash, list)),
                Err(e) => view.notify(false, format!("Interactive rebase: {e}")),
            },
            RowAction::PushUpTo(hash) => match dialogs::push_dialog(view) {
                Some(Dialog::Push { remote, remotes, local, remote_branch, force, tags, has_upstream, .. }) => {
                    let ahead = view.jobs.git
                        .read(&["rev-list", "--count", &format!("{remote}/{remote_branch}..{hash}")])
                        .ok()
                        .and_then(|s| s.trim().parse().ok())
                        .unwrap_or(0);
                    let revision = Some(hash);
                    view.dialog = Some(Dialog::Push {
                        revision, remote, remotes, local, remote_branch, set_upstream: false, force, tags, ahead, has_upstream,
                    });
                }
                _ => view.notify(false, "Push: no remote configured".into()),
            },
        }
    }
}

/// Per-frame state shared by every row.
struct RowCtx<'a> {
    head_hash: Option<String>,
    /// Tip of the branch the menu acts on (the pane's branch, else HEAD).
    tip_hash: Option<String>,
    /// Branch the menu acts on when it is not checked out: actions check it out first.
    checkout_first: Option<String>,
    /// Branch the menu acts on (the pane's branch, else the checkout).
    current: Option<String>,
    repo_state: git_core::repo_state::RepoState,
    /// Commits the context menu acts on when more than one is selected.
    sel_commits: Vec<&'a Commit>,
    columns: Columns,
    label_prefs: LabelPrefs,
    dark: bool,
    /// Commits not yet on the current branch's upstream.
    unpushed: &'a std::collections::HashSet<String>,
    upstream: Option<String>,
}

/// Top offset of every row plus the total height as the last entry.
fn row_offsets(commits: &[Commit], height: impl Fn(&Commit) -> f32) -> Vec<f32> {
    let mut offsets = Vec::with_capacity(commits.len() + 1);
    let mut acc = 0.0f32;
    for c in commits {
        offsets.push(acc);
        acc += height(c);
    }
    offsets.push(acc);
    offsets
}

/// Arrow / page / home / end / select-all navigation when no text field has focus.
fn keyboard_action(ui: &egui::Ui, view: &mut RepoView, n: usize) -> Option<RowAction> {
    if ui.ctx().memory(|m| m.focused().is_some()) || view.dialog.is_some() || !view.log.keyboard {
        return None;
    }
    let page = view.log.visible.len().max(1);
    let (down, up, pgdn, pgup, home, end, shift, all) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::ArrowUp),
            i.key_pressed(egui::Key::PageDown),
            i.key_pressed(egui::Key::PageUp),
            i.key_pressed(egui::Key::Home),
            i.key_pressed(egui::Key::End),
            i.modifiers.shift,
            i.modifiers.command && i.key_pressed(egui::Key::A),
        )
    });
    if all {
        return Some(RowAction::SelectAll);
    }
    let target = match view.log.selected {
        _ if home => 0,
        _ if end => n - 1,
        Some(s) if down => (s + 1).min(n - 1),
        Some(s) if up => s.saturating_sub(1),
        Some(s) if pgdn => (s + page).min(n - 1),
        Some(s) if pgup => s.saturating_sub(page),
        None if down || up || pgdn || pgup => 0,
        _ => return None,
    };
    view.log.scroll_to = Some(target);
    Some(if shift { RowAction::Extend(target) } else { RowAction::Select(target) })
}

/// One commit row to paint: its data, graph segment, geometry and selection state.
struct RowData<'a> {
    i: usize,
    c: &'a Commit,
    graph: &'a RowPrint,
    rect: Rect,
    labels: &'a [RefLabel],
    is_sel: bool,
}

/// Paints one commit row and records its click / context-menu actions.
fn row(ui: &mut egui::Ui, ctx: &RowCtx, r: &RowData, actions: &mut Vec<RowAction>) {
    let resp = ui.interact(r.rect, ui.scope_id().with(("log_row", r.i)), Sense::click());
    paint_background(ui, ctx, r, resp.hovered());
    if let Some(icon) = paint_cells(ui, ctx, r) {
        // Icon-only tags: the names show on hover (hover-only, so row clicks still pass through).
        let names: Vec<&str> = split_labels(r.labels).1.iter().map(|l| l.name.as_str()).collect();
        ui.interact(icon, ui.scope_id().with(("log_tag_icon", r.i)), Sense::hover()).on_hover_text(names.join("\n"));
    }
    handle_interaction(ui, ctx, r, resp, actions);
}

/// Selection / hover background, inset so it reads as a rounded pill.
fn paint_background(ui: &egui::Ui, ctx: &RowCtx, r: &RowData, hovered: bool) {
    let painter = ui.painter_at(r.rect);
    let bg = r.rect.shrink2(Vec2::new(2.0, 1.0));
    if r.is_sel {
        // Theme's selected-row tint with an outline (`--row-selected-bg` / `--row-selected-border`).
        painter.rect_filled(bg, 6.0, crate::theme::var(ctx.dark, "row-selected-bg"));
        painter.rect_stroke(bg, 6.0, Stroke::new(1.0, crate::theme::var(ctx.dark, "row-selected-border")), egui::StrokeKind::Inside);
    } else if hovered {
        painter.rect_filled(bg, 6.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.5));
    }
}

/// Paints the graph, subject, labels and metadata cells; returns the rect of a tag icon, if any.
fn paint_cells(ui: &egui::Ui, ctx: &RowCtx, r: &RowData) -> Option<Rect> {
    let (c, rect) = (r.c, r.rect);
    let (dark, prefs) = (ctx.dark, ctx.label_prefs);
    let groups = label_groups(r.labels, prefs);
    let painter = ui.painter_at(rect);
    let row_h = rect.height();
    let top_line = label_lines(&groups).0;
    let cy = rect.top() + if top_line { LABEL_LINE_H } else { 0.0 } + ROW_H / 2.0;
    let is_merge = c.parents.len() > 1;
    let weak_color = ui.visuals().weak_text_color();
    let text_color = if is_merge && !r.is_sel { weak_color } else { ui.visuals().text_color() };

    let Columns { order, fixed, visible: vis } = ctx.columns;
    let (lefts, ws) = col_layout(order, fixed, rect.width());
    // The leftmost column is inset so its content clears the rounded selection background.
    let cell = |k: usize| {
        let inset = if order[0] == k { 8.0 } else { 0.0 };
        Rect::from_min_size(Pos2::new(rect.left() + lefts[k] + inset, rect.top()), Vec2::new(ws[k] - inset, row_h))
    };

    let sc = cell(0);
    let is_head = ctx.head_hash.as_deref() == Some(c.hash.as_str());
    let graph_w = paint_graph(&painter, Rect::from_min_max(sc.min, rect.right_bottom()), cy, r.graph, is_head, is_merge, dark);
    let mut subject_left = sc.left() + graph_w + 4.0;
    if ctx.unpushed.contains(&c.hash) {
        subject_left += paint_unpushed(&ui.painter_at(sc), subject_left + 2.0, cy, dark) + 6.0;
    }
    let subject_rect = Rect::from_min_max(
        Pos2::new(subject_left, rect.top()),
        Pos2::new((sc.right() - 8.0).max(subject_left), rect.bottom()),
    );
    let mut icon = paint_subject_and_labels(
        &ui.painter_at(subject_rect), subject_rect.left() + 2.0, rect.top(), cy, &c.subject, text_color, !is_merge,
        &groups, dark,
    );
    // Branches / Tags columns (both groups share column 1 as "Refs").
    let cols = [prefs.branch_col(), prefs.tag_col()];
    for k in [1, 5].into_iter().filter(|&k| vis[k]) {
        let mut col = cell(k);
        col.max.x -= 4.0;
        let cp = ui.painter_at(col);
        let mut x = col.left();
        for (g, _) in groups.iter().zip(cols).filter(|(_, at)| *at == Some(k)) {
            let (end, r) = paint_pills(&cp, x, cy, g.labels, g.style, dark, text_color, weak_color);
            x = end;
            icon = icon.or(r);
        }
    }
    if vis[2] {
        let ac = cell(2);
        let ap = ui.painter_at(Rect::from_min_max(ac.min, Pos2::new(ac.right() - 6.0, ac.bottom())));
        paint_avatar(&ap, Rect::from_center_size(Pos2::new(ac.left() + 8.0, cy), Vec2::splat(16.0)), &c.author_name, dark);
        let left = Pos2::new(ac.left() + 22.0, cy);
        paint_elided(&ap, left, ac.width() - 22.0 - CELL_GAP, &c.author_name, FontId::proportional(13.0), text_color);
    }
    if vis[3] {
        let hc = cell(3);
        let hash = &c.hash[..c.hash.len().min(7)];
        paint_elided(&painter, Pos2::new(hc.left(), cy), hc.width() - CELL_GAP, hash, FontId::monospace(12.5), text_color);
    }
    if vis[4] {
        let (dc, font) = (cell(4), FontId::proportional(13.0));
        let max_w = dc.width() - CELL_GAP;
        let full = format_time(c.commit_time);
        // Too narrow for the time: show just the day (the row tooltip has the full time).
        let fits = painter.layout_no_wrap(full.clone(), font.clone(), text_color).size().x <= max_w;
        let text = if fits { full.as_str() } else { full.split(" at ").next().unwrap_or(&full) };
        paint_elided(&painter, Pos2::new(dc.left(), cy), max_w, text, font, text_color);
    }
    icon
}

/// Single line of text, vertically centered on `left_center`, cut with "…" to stay within `max_w`.
fn paint_elided(p: &egui::Painter, left_center: Pos2, max_w: f32, text: &str, font: FontId, color: egui::Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(0.0));
    let g = p.layout_job(job);
    p.galley(left_center - Vec2::new(0.0, g.size().y / 2.0), g, color);
}

/// Click selection, hover tooltip and the context menu.
fn handle_interaction(ui: &egui::Ui, ctx: &RowCtx, r: &RowData, resp: egui::Response, actions: &mut Vec<RowAction>) {
    let (i, c) = (r.i, r.c);
    let resp = if ctx.unpushed.contains(&c.hash) {
        resp.on_hover_text(format!("Not pushed to {}", ctx.upstream.as_deref().unwrap_or("upstream")))
    } else {
        resp
    };
    if resp.clicked() {
        let m = ui.input(|i| i.modifiers);
        actions.push(if m.shift {
            RowAction::Extend(i)
        } else if m.command || m.ctrl {
            RowAction::Toggle(i)
        } else {
            RowAction::Select(i)
        });
    } else if resp.secondary_clicked() && !r.is_sel {
        // Right-click inside the selection keeps it, so the menu acts on all of it.
        actions.push(RowAction::Select(i));
    }
    resp.on_hover_text_at_pointer(format!(
        "{}\n{} <{}>\n{}",
        c.short_hash(),
        c.author_name,
        c.author_email,
        crate::ui::format_full_time(c.author_time)
    ))
    .context_menu(|ui| {
        if r.is_sel && ctx.sel_commits.len() > 1 {
            multi_menu(ui, &ctx.sel_commits, ctx.current.as_deref(), ctx.checkout_first.as_deref(), ctx.repo_state, actions);
        } else {
            let is_tip = ctx.tip_hash.as_deref() == Some(c.hash.as_str());
            row_menu(ui, c, is_tip, ctx.current.as_deref(), ctx.checkout_first.as_deref(), ctx.repo_state, actions);
        }
    });
}
