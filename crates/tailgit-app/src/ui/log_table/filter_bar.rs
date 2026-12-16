//! Filter bar above the commit log: search box, branch picker, filter popover, column toggles.

use eframe::egui::{self, Vec2};

use super::columns::col_visibility;
use crate::repo::RepoView;

/// Roomy single-line input used inside the filter popover.
fn text_input<'a>(value: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(value)
        .hint_text(hint.to_string())
        .desired_width(240.0)
        .margin(egui::Margin::symmetric(10, 7))
}

/// Calendar picker for an optional `YYYY-MM-DD` filter value (empty string = unset).
fn date_field(ui: &mut egui::Ui, id: &str, value: &mut String) {
    ui.horizontal(|ui| {
        match value.trim().parse::<jiff::civil::Date>() {
            Ok(mut d) => {
                let before = d;
                ui.add(egui_extras::DatePickerButton::new(&mut d).id_salt(id).show_icon(true));
                if d != before {
                    *value = d.to_string();
                }
                if ui.small_button("\u{f00d}").on_hover_text("Clear").clicked() {
                    value.clear();
                }
            }
            Err(_) => {
                if ui.button("\u{f073}  Pick a date").clicked() {
                    *value = jiff::Zoned::now().date().to_string();
                }
            }
        }
    });
}


fn v(dark: bool, key: &str) -> egui::Color32 {
    crate::theme::var(dark, key)
}

/// Single-line rich label: (text, font, color) runs.
fn job(runs: &[(&str, egui::FontId, egui::Color32)]) -> egui::text::LayoutJob {
    let mut j = egui::text::LayoutJob::default();
    for (t, f, c) in runs {
        let mut fmt = egui::TextFormat::simple(f.clone(), *c);
        fmt.valign = egui::Align::Center;
        j.append(t, 0.0, fmt);
    }
    j
}

/// Elevated control button (`th-ctrl`), or the soft-blue pill when `pill` (active filters).
fn ctrl_button(ui: &mut egui::Ui, text: egui::text::LayoutJob, pill: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (fill, stroke, hover) = if pill {
        (v(dark, "filter-pill-bg"), v(dark, "filter-pill-border"), v(dark, "filter-pill-bg"))
    } else {
        (v(dark, "ctrl-bg"), v(dark, "ctrl-border"), v(dark, "ctrl-hover"))
    };
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.hovered.weak_bg_fill = hover;
        w.hovered.bg_stroke = egui::Stroke::new(1.0, stroke);
        w.active.bg_stroke = egui::Stroke::new(1.0, stroke);
        w.open.bg_stroke = egui::Stroke::new(1.0, stroke);
        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
        ui.add(egui::Button::new(text).fill(fill).stroke(egui::Stroke::new(1.0, stroke)).corner_radius(6.0).min_size(egui::vec2(0.0, 26.0)))
    })
    .inner
}

/// Frameless monospace toggle (`.*`, `Cc`): hover tint, blue pill when on.
fn text_toggle(ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str) -> bool {
    let dark = ui.visuals().dark_mode;
    let color = if *on { v(dark, "filter-pill-text") } else { v(dark, "text-secondary") };
    let g = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::monospace(11.0), color);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 12.0, 26.0), egui::Sense::click());
    let bg = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 22.0));
    if *on {
        ui.painter().rect_filled(bg, 4.0, v(dark, "filter-pill-bg"));
    } else if resp.hovered() {
        ui.painter().rect_filled(bg, 4.0, v(dark, "sidebar-hover"));
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    let resp = resp.on_hover_text(tip);
    if resp.clicked() {
        *on = !*on;
    }
    resp.clicked()
}

/// "Text or hash" search: white input, 6px corners, leading magnifier.
fn search_box(ui: &mut egui::Ui, text: &mut String) -> (egui::Response, bool) {
    let dark = ui.visuals().dark_mode;
    let resp = ui
        .scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for s in [&mut w.inactive, &mut w.hovered] {
                s.corner_radius = egui::CornerRadius::same(6);
                s.bg_stroke = egui::Stroke::new(1.0, v(dark, "input-border"));
            }
            w.active.corner_radius = egui::CornerRadius::same(6);
            ui.visuals_mut().extreme_bg_color = v(dark, "input-bg");
            ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text("Text or hash")
                    .font(egui::FontId::proportional(12.0))
                    .margin(egui::Margin { left: 30, right: 26, top: 5, bottom: 5 })
                    .desired_width(240.0 - 38.0),
            )
        })
        .inner;
    ui.painter().text(
        resp.rect.left_center() + egui::vec2(15.0, 0.0),
        egui::Align2::CENTER_CENTER,
        "\u{f002}",
        egui::FontId::proportional(11.0),
        v(dark, "text-muted"),
    );
    // Trailing clear (X) button, shown only while there is text.
    let mut cleared = false;
    if !text.is_empty() {
        let rect = egui::Rect::from_center_size(resp.rect.right_center() - egui::vec2(14.0, 0.0), egui::vec2(18.0, 18.0));
        let x = ui.interact(rect, resp.id.with("clear"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let color = if x.hovered() {
            ui.painter().rect_filled(rect, 4.0, v(dark, "sidebar-hover"));
            v(dark, "text-secondary")
        } else {
            v(dark, "text-muted")
        };
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "\u{f00d}", egui::FontId::proportional(10.0), color);
        if x.clicked() {
            text.clear();
            resp.request_focus();
            cleared = true;
        }
    }
    (resp, cleared)
}

pub fn filter_bar(ui: &mut egui::Ui, view: &mut RepoView) {
    let mut apply = false;
    let mut load_more = false;
    let enter = |ui: &egui::Ui, r: &egui::Response| {
        r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    };
    let dark = ui.visuals().dark_mode;
    let log = &mut view.log;
    let inputs = &mut log.inputs;
    let data = &log.data;
    let loading = log.loading;
    let bar = egui::Frame::new().fill(v(dark, "filterbar-bg")).inner_margin(egui::Margin::symmetric(14, 8));
    let out = bar.show(ui, |ui| {
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
    ui.horizontal_wrapped(|ui| {
        let (muted, secondary) = (v(dark, "text-muted"), v(dark, "text-secondary"));
        let text_c = v(dark, "ctrl-text");
        let f12 = egui::FontId::proportional(12.0);
        // Search box with its modifiers tucked right next to it.
        let (r, cleared) = search_box(ui, &mut inputs.text);
        apply |= enter(ui, &r) || cleared;
        ui.spacing_mut().item_spacing.x = 2.0;
        apply |= text_toggle(ui, &mut inputs.regex, ".*", "Regex");
        apply |= text_toggle(ui, &mut inputs.match_case, "Cc", "Match case");
        ui.spacing_mut().item_spacing.x = 8.0;

        // Branch scope picker.
        let branch_text = inputs.branch.clone().unwrap_or_else(|| "All".into());
        let shown: String = if branch_text.chars().count() > 24 { format!("{}…", branch_text.chars().take(23).collect::<String>()) } else { branch_text };
        let mut choice: Option<Option<String>> = None;
        let scope = ctrl_button(
            ui,
            job(&[
                ("\u{f126}", egui::FontId::proportional(11.0), muted),
                (&format!("  {shown}  "), f12.clone(), text_c),
                ("\u{f078}", egui::FontId::proportional(8.0), muted),
            ]),
            false,
        )
        .on_hover_text("Branch scope");
        egui::Popup::menu(&scope).show(|ui| {
            ui.set_min_width(220.0);
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                if ui.selectable_label(inputs.branch.is_none(), "All branches").clicked() {
                    choice = Some(None);
                }
                if ui.selectable_label(inputs.branch.as_deref() == Some("HEAD"), "HEAD").clicked() {
                    choice = Some(Some("HEAD".into()));
                }
                if let Some(d) = data {
                    for b in d.refs.local.iter().chain(d.refs.remote.iter()) {
                        if ui.selectable_label(inputs.branch.as_deref() == Some(b.name.as_str()), &b.name).clicked() {
                            choice = Some(Some(b.name.clone()));
                        }
                    }
                }
            });
        });
        if let Some(c) = choice {
            inputs.branch = c;
            apply = true;
        }

        // Secondary filters live in a popover to keep the bar calm.
        let active = [&inputs.user, &inputs.after, &inputs.before, &inputs.paths]
            .iter()
            .filter(|v| !v.trim().is_empty())
            .count()
            + inputs.no_merges as usize;
        let label = if active > 0 { format!("  Filters \u{b7} {active}") } else { "  Filters".to_string() };
        let (icon_c, label_c) = if active > 0 { (v(dark, "filter-pill-text"), v(dark, "filter-pill-text")) } else { (muted, text_c) };
        let btn = ctrl_button(ui, job(&[("\u{f0b0}", egui::FontId::proportional(10.5), icon_c), (&label, f12.clone(), label_c)]), active > 0);
        egui::Popup::menu(&btn)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_min_width(320.0);
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 14.0);
                    egui::Grid::new("filter_grid")
                        .num_columns(2)
                        .striped(false)
                        .spacing([16.0, 14.0])
                        .show(ui, |ui| {
                            ui.label("Author");
                            let r = ui.add(text_input(&mut inputs.user, "name, name2"));
                            apply |= enter(ui, &r);
                            ui.end_row();

                            ui.label("After");
                            date_field(ui, "filter_after", &mut inputs.after);
                            ui.end_row();

                            ui.label("Before");
                            date_field(ui, "filter_before", &mut inputs.before);
                            ui.end_row();

                            ui.label("Paths");
                            let r = ui.add(text_input(&mut inputs.paths, "src, README.md"));
                            apply |= enter(ui, &r);
                            ui.end_row();
                        });
                    apply |= ui
                        .checkbox(&mut inputs.no_merges, "Hide merge commits")
                        .on_hover_text("Exclude merge commits (MR / PR merges)")
                        .changed();
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if ui.button("Apply").clicked() {
                            apply = true;
                            ui.close();
                        }
                        if ui.button("Reset").clicked() {
                            let (b, t, r, c) =
                                (inputs.branch.clone(), inputs.text.clone(), inputs.regex, inputs.match_case);
                            *inputs = Default::default();
                            inputs.branch = b;
                            inputs.text = t;
                            inputs.regex = r;
                            inputs.match_case = c;
                            apply = true;
                        }
                    });
                });
            });

        // Column visibility.
        let cols_btn = ctrl_button(ui, job(&[("\u{f0db}", egui::FontId::proportional(11.0), muted), ("  Columns", f12.clone(), text_c)]), false);
        egui::Popup::menu(&cols_btn)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let mut vis = col_visibility(ui.ctx());
                ui.add_enabled(false, egui::Checkbox::new(&mut true, "Subject"));
                for (k, name) in ["Author", "Hash", "Date"].into_iter().enumerate() {
                    ui.checkbox(&mut vis[k], name);
                }
                let mut c = super::columns::log_columns(ui.ctx());
                c.visible = vis;
                super::columns::set_log_columns(ui.ctx(), c);
            });

        let clear = job(&[("\u{f00d}", egui::FontId::proportional(10.0), secondary), ("  Clear", f12.clone(), secondary)]);
        if !inputs.is_empty() && ui.add(egui::Button::new(clear).frame(false).min_size(egui::vec2(0.0, 26.0))).clicked() {
            *inputs = Default::default();
            apply = true;
        }
        if loading {
            ui.spinner();
        }
        if let Some(d) = data {
            ui.label(egui::RichText::new(format!("{} commits", d.commits.len())).size(12.0).color(muted));
            if d.truncated && ui.small_button("Load more").clicked() {
                load_more = true;
            }
        }
    });
    });
    let r = out.response.rect;
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, egui::Stroke::new(1.0, v(dark, "filterbar-border")));
    if load_more {
        view.load_more();
    }
    if apply {
        view.apply_filter();
    }
}
