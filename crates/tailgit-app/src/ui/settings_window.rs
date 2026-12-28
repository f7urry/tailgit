//! Settings window (Cmd+,): a sidebar of categories with one page of cards each.

use eframe::egui::{self, RichText};

use crate::theme::css::EDITOR_FOLLOW_APP;
use crate::ui::conflicts::syntax::{self, Lang};
use crate::settings::{Appearance, LabelPosition, LabelPrefs, LabelStyle, RefColumns, Settings, SplitOrientation, TagStyle};

/// Egui temp-data keys read by the diff view.
pub const DIFF_FONT_SIZE: &str = "diff_font_size";
pub const DIFF_MARKS: &str = "diff_marks";
pub const LABEL_PREFS: &str = "label_prefs";

fn editor_font_size(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::NULL.with(DIFF_FONT_SIZE))).unwrap_or(12.5)
}

/// The font code is drawn with, as chosen in the editor settings.
pub fn editor_font(ctx: &egui::Context) -> egui::FontId {
    egui::FontId::new(editor_font_size(ctx), egui::FontFamily::Name(crate::theme::EDITOR_FAMILY.into()))
}

/// Height of one line of code at the chosen size.
pub fn editor_line_height(ctx: &egui::Context) -> f32 {
    (editor_font_size(ctx) + 9.0).max(18.0).round()
}

/// Pushes diff preferences to where the renderers read them.
pub fn publish(ctx: &egui::Context, s: &Settings) {
    syntax::set_highlight(s.editor_syntax);
    super::folder_panel::set_max_open_mb(s.max_open_mb);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::NULL.with(DIFF_FONT_SIZE), s.diff_font_size);
        d.insert_temp(egui::Id::NULL.with(DIFF_MARKS), s.diff_marks);
        d.insert_temp(egui::Id::NULL.with(LABEL_PREFS), LabelPrefs::of(s));
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    General,
    Appearance,
    Editor,
    History,
    Diff,
    Pull,
}

/// (tab, icon, icon color variable, label), in sidebar order.
const TABS: [(Tab, &str, &str, &str); 6] = [
    (Tab::General, "\u{f013}", "text-secondary", "General"),
    (Tab::Appearance, "\u{f53f}", "purple", "Appearance"),
    (Tab::Editor, "\u{f15c}", "orange", "Editor"),
    (Tab::History, "\u{f017}", "emerald", "History & Graph"),
    (Tab::Diff, "\u{f126}", "blue", "Diff & Merge"),
    (Tab::Pull, "\u{f063}", "teal", "Pull"),
];

const SIDEBAR_W: f32 = 180.0;

/// Height shared by every button, combo box and stepper in the window.
const CONTROL_H: f32 = 28.0;

fn dark(ui: &egui::Ui) -> bool {
    ui.visuals().dark_mode
}

fn v(ui: &egui::Ui, key: &str) -> egui::Color32 {
    crate::theme::var(dark(ui), key)
}

/// Small gray caption above a control (11px, muted).
fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(v(ui, "text-muted")));
}

/// Row label left of a control ("Theme", "Sort commits").
fn row_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(v(ui, "text-secondary")));
}

fn hairline(ui: &mut egui::Ui) {
    let x = ui.max_rect().x_range();
    let y = ui.cursor().top();
    ui.painter().hline(x, y + 0.5, egui::Stroke::new(1.0, v(ui, "ctrl-divider")));
    ui.add_space(1.0);
}

/// Tinted card (`th-toolbar`, rounded-xl, p-4) with a title row and a hairline under it.
fn card_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(v(ui, "toolbar-bg"))
        .stroke(egui::Stroke::new(1.0, v(ui, "toolbar-border")))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
}

fn card(ui: &mut egui::Ui, title: &str, hint: &str, add: impl FnOnce(&mut egui::Ui)) {
    card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().size(13.0).color(v(ui, "text-primary")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(hint).size(11.0).color(v(ui, "text-muted")));
            });
        });
        ui.add_space(4.0);
        hairline(ui);
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 10.0;
        add(ui);
    });
}

/// Controls with a preview on their right, or below them when the card is narrow.
fn with_preview(ui: &mut egui::Ui, s: &mut Settings, controls: impl FnOnce(&mut egui::Ui, &mut Settings), preview: impl FnOnce(&mut egui::Ui, &Settings)) {
    let total = ui.available_width();
    if total < 700.0 {
        controls(ui, s);
        preview(ui, s);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let column = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(egui::vec2((total - 16.0) * 7.0 / 12.0, 0.0), column, |ui| controls(ui, s));
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), column, |ui| preview(ui, s));
    });
}

/// Segmented control: 8px track (`--seg-track-bg`), white 6px active segment with a soft shadow.
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    let d = dark(ui);
    egui::Frame::new()
        .fill(v(ui, "seg-track-bg"))
        .stroke(egui::Stroke::new(1.0, v(ui, "seg-track-border")))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (val, label) in options {
                    let on = *value == *val;
                    let color = if on { v(ui, "text-primary") } else { v(ui, "seg-inactive-text") };
                    let g = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(12.5), color);
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 22.0, CONTROL_H - 4.0), egui::Sense::click());
                    let p = ui.painter();
                    if on {
                        if crate::theme::css::palette(d).shadow {
                            let c = egui::Color32::from_black_alpha(if d { 115 } else { 23 });
                            p.add(egui::Shadow { offset: [0, 1], blur: 3, spread: 0, color: c }.as_shape(r, 6));
                        }
                        let ring = if d { egui::Color32::TRANSPARENT } else { egui::Color32::from_black_alpha(15) };
                        p.rect(r, 6.0, v(ui, "seg-active-bg"), egui::Stroke::new(1.0, ring), egui::StrokeKind::Outside);
                    }
                    let c = if resp.hovered() { v(ui, "text-primary") } else { color };
                    let pos = r.center() - g.size() / 2.0;
                    p.galley_with_override_text_color(pos, g.clone(), c);
                    if on {
                        p.galley_with_override_text_color(pos + egui::vec2(0.35, 0.0), g, c);
                    }
                    if resp.clicked() {
                        *value = *val;
                    }
                }
            });
        });
}

/// Prototype checkbox: 15px rounded box, blue fill with a white check when on.
fn check(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    // The label wraps when the row is narrow (prototype: "Automatically apply non-conflicting changes").
    let wrap = (ui.available_width() - 23.0).max(80.0);
    let g = ui.painter().layout(label.to_string(), egui::FontId::proportional(12.5), v(ui, "text-primary"), wrap);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(15.0 + 8.0 + g.size().x, g.size().y.max(18.0)), egui::Sense::click());
    if resp.clicked() {
        *value = !*value;
    }
    let bx = egui::Rect::from_center_size(egui::pos2(r.left() + 7.5, r.center().y), egui::vec2(15.0, 15.0));
    let r = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), g.size().y.max(18.0)));
    let p = ui.painter();
    if *value {
        p.rect_filled(bx, 4.0, crate::theme::sys::accent(dark(ui)));
        let pts = [bx.left_top() + egui::vec2(3.8, 7.8), bx.left_top() + egui::vec2(6.4, 10.4), bx.left_top() + egui::vec2(11.2, 4.8)];
        p.add(egui::Shape::line(pts.to_vec(), egui::Stroke::new(1.8, egui::Color32::WHITE)));
    } else {
        let border = if resp.hovered() { v(ui, "text-muted") } else { v(ui, "input-border") };
        p.rect(bx, 4.0, v(ui, "input-bg"), egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    }
    p.galley(egui::pos2(bx.right() + 8.0, r.center().y - g.size().y / 2.0), g, v(ui, "text-primary"));
    resp
}

/// Elevated control button (`th-ctrl`).
fn ctrl_button(ui: &mut egui::Ui, text: &str, size: egui::Vec2) -> egui::Response {
    // `add_sized` centers the text when the button is wider than it.
    ui.add_sized(
        size,
        egui::Button::new(RichText::new(text).size(12.5).color(v(ui, "ctrl-text")))
            .wrap_mode(egui::TextWrapMode::Truncate)
            .fill(v(ui, "ctrl-bg"))
            .stroke(egui::Stroke::new(1.0, v(ui, "ctrl-border")))
            .corner_radius(6.0),
    )
}

/// `−  12.0 pt  +` stepper; `full` stretches it to the column width.
fn stepper(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, full: bool) {
    let secondary = v(ui, "text-secondary");
    egui::Frame::new()
        .fill(v(ui, "ctrl-bg"))
        .stroke(egui::Stroke::new(1.0, v(ui, "ctrl-border")))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 0))
        .show(ui, |ui| {
            if full {
                ui.set_width(ui.available_width());
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().interact_size.y = CONTROL_H - 2.0;
                let minus = egui::Button::new(RichText::new("\u{2212}").strong().color(secondary)).frame(false);
                if ui.add(minus).clicked() {
                    *value = (*value - 0.5).max(*range.start());
                }
                let drag = |ui: &mut egui::Ui, value: &mut f32| {
                    ui.scope(|ui| {
                        let w = &mut ui.visuals_mut().widgets;
                        for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                            s.weak_bg_fill = egui::Color32::TRANSPARENT;
                            s.bg_stroke = egui::Stroke::NONE;
                        }
                        ui.style_mut().override_font_id = Some(egui::FontId::monospace(12.0));
                        ui.spacing_mut().interact_size.x = 64.0;
                        ui.add(egui::DragValue::new(value).range(range.clone()).speed(0.1).suffix(" pt").custom_formatter(|v, _| format!("{v:.1}")));
                    });
                };
                if full {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let plus = egui::Button::new(RichText::new("+").strong().color(secondary)).frame(false);
                        if ui.add(plus).clicked() {
                            *value = (*value + 0.5).min(*range.end());
                        }
                        ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| drag(ui, value));
                    });
                } else {
                    drag(ui, value);
                    let plus = egui::Button::new(RichText::new("+").strong().color(secondary)).frame(false);
                    if ui.add(plus).clicked() {
                        *value = (*value + 0.5).min(*range.end());
                    }
                }
            });
        });
}

fn combo_full(id: impl std::hash::Hash + std::fmt::Debug, selected: impl Into<String>, width: f32) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id).selected_text(RichText::new(selected.into()).size(12.5)).width(width).height(320.0)
}

/// Two equal columns.
fn columns2(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.columns(2, |c| {
        c[0].vertical(left);
        c[1].vertical(right);
    });
}

fn appearance_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Theme & Color Scheme", "Live sync", |ui| {
        ui.horizontal(|ui| {
            row_label(ui, "Theme");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Listed reversed: the right-to-left layout flips them to System, Light, Dark.
                let mut v = s.appearance;
                ui.horizontal(|ui| segmented(ui, &mut v, &[(Appearance::Dark, "Dark"), (Appearance::Light, "Light"), (Appearance::System, "System")]));
                s.appearance = v;
            });
        });
        let registry = crate::theme::css::registry();
        let w = (ui.available_width() - 12.0) / 2.0;
        ui.columns(2, |c| {
            for (ui, (label, is_dark)) in c.iter_mut().zip([("Light scheme", false), ("Dark scheme", true)]) {
                ui.spacing_mut().item_spacing.y = 4.0;
                caption(ui, label);
                let current = if is_dark { &mut s.dark_scheme } else { &mut s.light_scheme };
                let shown = if is_dark { current.clone() } else { format!("{current} Light") };
                combo_full(("scheme", is_dark), shown, w - 6.0).show_ui(ui, |ui| {
                    for scheme in registry.names(is_dark) {
                        let text = if scheme.builtin { scheme.name.clone() } else { format!("{} (custom)", scheme.name) };
                        ui.selectable_value(current, scheme.name.clone(), text);
                    }
                });
            }
        });
        ui.add_space(-4.0);
        caption(ui, "Custom themes");
        ui.add_space(-6.0);
        ui.spacing_mut().button_padding.x = 4.0;
        ui.columns(4, |c| {
            let full = |ui: &egui::Ui| egui::vec2(ui.available_width(), CONTROL_H);
            let sz = full(&c[0]);
            if ctrl_button(&mut c[0], "Import…", sz).on_hover_text("Add a .css file of --variables to the themes folder").clicked() {
                if let Some(file) = rfd::FileDialog::new().add_filter("CSS theme", &["css"]).pick_file() {
                    match crate::theme::css::import(&file) {
                        Ok(_) => crate::theme::apply_schemes(c[0].ctx(), s, true),
                        Err(e) => { c[0].ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("theme_error"), e)); }
                    }
                }
            }
            if ctrl_button(&mut c[1], "Reload", sz).on_hover_text("Re-read the themes folder").clicked() {
                crate::theme::apply_schemes(c[1].ctx(), s, true);
            }
            if ctrl_button(&mut c[2], "Open folder", sz).clicked() {
                if let Some(dir) = crate::theme::css::user_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("open").arg(&dir).spawn();
                }
            }
            let (light, dark_name) = (s.light_scheme.clone(), s.dark_scheme.clone());
            let export = ctrl_button(&mut c[3], "Export…", sz).on_hover_text("Save the selected app or editor scheme as a .css theme file");
            egui::Popup::menu(&export).show(|ui| {
                for (label, name, is_dark) in [(format!("Light: {light}"), &light, false), (format!("Dark: {dark_name}"), &dark_name, true)] {
                    if ui.button(label).clicked() {
                        ui.close();
                        let file = format!("{}-{}.css", name.to_lowercase().replace(' ', "-"), if is_dark { "dark" } else { "light" });
                        if let Some(dest) = rfd::FileDialog::new().add_filter("CSS theme", &["css"]).set_file_name(file).save_file() {
                            if let Err(e) = crate::theme::css::export(name, is_dark, &dest) {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("theme_error"), e));
                            }
                        }
                    }
                }
                ui.separator();
                let editors = [(false, s.editor_light_scheme.clone()), (true, s.editor_dark_scheme.clone())];
                for (is_dark, name) in editors {
                    let mode = if is_dark { "dark" } else { "light" };
                    if ui.button(format!("Editor {mode}: {}", editor_scheme_label(&name))).clicked() {
                        ui.close();
                        let file = format!("{}-editor-{mode}.css", name.to_lowercase().replace(' ', "-"));
                        if let Some(dest) = rfd::FileDialog::new().add_filter("CSS theme", &["css"]).set_file_name(file).save_file() {
                            if let Err(e) = crate::theme::css::export_editor(is_dark, &dest) {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("theme_error"), e));
                            }
                        }
                    }
                }
            });
        });
        let err: Option<String> = ui.ctx().data(|d| d.get_temp(egui::Id::NULL.with("theme_error")));
        for e in err.iter().chain(registry.errors.iter()).take(4) {
            ui.label(RichText::new(e).small().color(crate::theme::sys::red(dark(ui))));
        }
    });
}

/// Java sample for the editor preview: keyword, string, number, comment, annotation, method and field colors.
const EDITOR_PREVIEW: &str = "public class Greeter {\n    private final String prefix;\n    // Greets someone politely\n    @Override\n    public String greet(String name) {\n        return prefix + name.repeat(2) + \"!\" + MAX_COUNT;\n    }\n}";

fn editor_scheme_label(name: &str) -> String {
    if name == EDITOR_FOLLOW_APP { "Same as app scheme".into() } else { name.into() }
}

fn editor_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Editor Theme & Color Scheme", "Diff, merge & file editor", |ui| {
        with_preview(
            ui,
            s,
            |ui, s| {
                ui.spacing_mut().item_spacing.y = 10.0;
                let registry = crate::theme::css::registry();
                let w = ui.available_width();
                ui.columns(2, |c| {
                    for (ui, (label, is_dark)) in c.iter_mut().zip([("Light editor scheme", false), ("Dark editor scheme", true)]) {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        caption(ui, label);
                        let current = if is_dark { &mut s.editor_dark_scheme } else { &mut s.editor_light_scheme };
                        combo_full(("editor_scheme", is_dark), editor_scheme_label(current), w / 2.0 - 10.0).show_ui(ui, |ui| {
                            ui.selectable_value(current, EDITOR_FOLLOW_APP.to_string(), "Same as app scheme");
                            ui.separator();
                            for scheme in registry.editor_names(is_dark) {
                                let text = if scheme.builtin { scheme.name.clone() } else { format!("{} (custom)", scheme.name) };
                                ui.selectable_value(current, scheme.name.clone(), text);
                            }
                        });
                    }
                });
                ui.columns(2, |c| {
                    c[0].spacing_mut().item_spacing.y = 4.0;
                    caption(&mut c[0], "Editor font");
                    let selected = if s.editor_font == "System" { "System (SF Mono)" } else { &s.editor_font }.to_string();
                    combo_full("editor_font", selected, w / 2.0 - 10.0).show_ui(&mut c[0], |ui| {
                        ui.selectable_value(&mut s.editor_font, "System".to_string(), "System (SF Mono)");
                        ui.separator();
                        for name in crate::theme::monospace_families() {
                            ui.selectable_value(&mut s.editor_font, name.clone(), name);
                        }
                    });
                    c[1].spacing_mut().item_spacing.y = 4.0;
                    caption(&mut c[1], "Editor font size");
                    stepper(&mut c[1], &mut s.diff_font_size, 9.0..=24.0, true);
                });
                check(ui, &mut s.editor_syntax, "Syntax colors")
                    .on_hover_text("Color keywords, strings and comments. Off shows code as plain text; added and removed lines stay marked.");
                ui.label(
                    RichText::new("Colors of the diff panel, merge window, file editor and conflicts dialog. Add your own with Import… using a .css file marked /* @kind: editor */.")
                        .size(11.5)
                        .color(v(ui, "text-muted")),
                );
            },
            |ui, _| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let d = dark(ui);
                caption(ui, if d { "Preview (dark)" } else { "Preview (light)" });
                let pal = syntax::palette(d);
                let font = editor_font(ui.ctx());
                let line_h = editor_line_height(ui.ctx());
                egui::Frame::new()
                    .fill(pal.bg)
                    .stroke(egui::Stroke::new(1.0, v(ui, "ctrl-divider")))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let lines = EDITOR_PREVIEW.lines().count();
                            let gutter: Vec<String> = (1..=lines).map(|n| n.to_string()).collect();
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&gutter.join("\n"), 0.0, egui::TextFormat { font_id: font.clone(), color: pal.lineno, line_height: Some(line_h), ..Default::default() });
                            ui.add(egui::Label::new(job).selectable(false));
                            let code = syntax::job(EDITOR_PREVIEW, Lang::Java, &pal, &font, line_h);
                            // Cut long lines at the edge; truncating would drop every line after the first.
                            egui::ScrollArea::horizontal().id_salt("editor_preview").show(ui, |ui| {
                                ui.add(egui::Label::new(code).selectable(false).extend());
                            });
                        });
                    });
            },
        );
    });
}

fn typography_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Typography & Text Rendering", "Interface", |ui| {
        let total = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(egui::vec2((total - 12.0) * 7.0 / 12.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                caption(ui, "Interface font");
                let filter_id = egui::Id::NULL.with("font_filter");
                combo_full(
                    "ui_font",
                    match s.ui_font.as_str() {
                        "Inter" => "Inter (bundled)",
                        "System" => "System (SF Pro)",
                        n => n,
                    },
                    ui.available_width() - 6.0,
                )
                .show_ui(ui, |ui| {
                    let mut filter: String = ui.data_mut(|d| d.get_temp(filter_id).unwrap_or_default());
                    ui.add(egui::TextEdit::singleline(&mut filter).hint_text("Search fonts…").desired_width(180.0));
                    ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));
                    let q = filter.to_lowercase();
                    for (id, label) in [("Inter", "Inter (bundled)"), ("System", "System (SF Pro)")] {
                        if q.is_empty() || label.to_lowercase().contains(&q) {
                            ui.selectable_value(&mut s.ui_font, id.to_string(), label);
                        }
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for name in crate::theme::system_families() {
                            if q.is_empty() || name.to_lowercase().contains(&q) {
                                ui.selectable_value(&mut s.ui_font, name.clone(), name);
                            }
                        }
                    });
                });
            });
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                caption(ui, "UI Font size");
                stepper(ui, &mut s.ui_font_size, 10.0..=20.0, true);
            });
        });
        columns2(
            ui,
            |ui| {
                check(ui, &mut s.text_hinting, "Sharp text (hinting)")
                    .on_hover_text("Snap glyph outlines to the pixel grid for crisper text.");
            },
            |ui| {
                check(ui, &mut s.text_subpixel, "Sub-pixel positioning")
                    .on_hover_text("Smoother letter spacing, but text looks slightly blurrier.");
            },
        );
    });
}

fn diff_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Diff View", "Layout", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            check(ui, &mut s.diff_marks, "Show -+ marks");
            check(ui, &mut s.side_by_side, "Side-by-side");
        });
    });
}

fn history_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Commit History & Branch Graph", "Interactive graph preview", |ui| {
        with_preview(
            ui,
            s,
            |ui, s| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    row_label(ui, "Sort commits");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.horizontal(|ui| segmented(ui, &mut s.sort_topo, &[(false, "By date"), (true, "Topologically")]));
                    });
                });
                let w = ui.available_width();
                ui.columns(2, |cc| {
                    cc[0].spacing_mut().item_spacing.y = 4.0;
                    cc[1].spacing_mut().item_spacing.y = 4.0;
                    caption(&mut cc[0], "Branch labels");
                    combo_full("label_position", LabelPosition::ALL.iter().find(|(v, _)| *v == s.label_position).map_or("", |(_, n)| *n), w / 2.0 - 10.0)
                        .show_ui(&mut cc[0], |ui| {
                            for (v, name) in LabelPosition::ALL {
                                ui.selectable_value(&mut s.label_position, v, name);
                            }
                        });
                    caption(&mut cc[1], "Branch style");
                    combo_full("label_style", LabelStyle::ALL.iter().find(|(v, _)| *v == s.label_style).map_or("", |(_, n)| *n), w / 2.0 - 10.0)
                        .show_ui(&mut cc[1], |ui| {
                            for (v, name) in LabelStyle::ALL {
                                ui.selectable_value(&mut s.label_style, v, name);
                            }
                        });
                });
                ui.columns(2, |cc| {
                    cc[0].spacing_mut().item_spacing.y = 4.0;
                    cc[1].spacing_mut().item_spacing.y = 4.0;
                    caption(&mut cc[0], "Tag labels");
                    combo_full("tag_position", LabelPosition::ALL.iter().find(|(v, _)| *v == s.tag_position).map_or("", |(_, n)| *n), w / 2.0 - 10.0)
                        .show_ui(&mut cc[0], |ui| {
                            for (v, name) in LabelPosition::ALL {
                                ui.selectable_value(&mut s.tag_position, v, name);
                            }
                        });
                    caption(&mut cc[1], "Tag style");
                    combo_full("tag_style", TagStyle::ALL.iter().find(|(v, _)| *v == s.tag_style).map_or("", |(_, n)| *n), w / 2.0 - 10.0)
                        .show_ui(&mut cc[1], |ui| {
                            for (v, name) in TagStyle::ALL {
                                ui.selectable_value(&mut s.tag_style, v, name);
                            }
                        });
                });
                if s.label_position == LabelPosition::Column && s.tag_position == LabelPosition::Column {
                    ui.horizontal(|ui| {
                        row_label(ui, "Ref columns");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                segmented(ui, &mut s.ref_columns, &[(RefColumns::Shared, "Share column as Refs"), (RefColumns::Separate, "Separate columns")])
                            });
                        });
                    });
                }
                ui.horizontal(|ui| {
                    check(ui, &mut s.branch_click_split, "Open split panel on branch click")
                        .on_hover_text("Clicking a branch in the sidebar shows its history next to the current checkout.");
                    if s.branch_click_split {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                segmented(ui, &mut s.split_orientation, &[(SplitOrientation::Horizontal, "\u{2630}  Horizontal"), (SplitOrientation::Vertical, "\u{25eb}  Vertical")])
                            });
                        });
                    }
                });
            },
            |ui, s| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    caption(ui, "Live Graph Preview");
                    if s.branch_click_split {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let o = if s.split_orientation == SplitOrientation::Horizontal { "Horizontal" } else { "Vertical" };
                            ui.label(RichText::new(format!("Split: {o}")).monospace().size(11.0).color(crate::theme::sys::accent(dark(ui))));
                        });
                    }
                });
                egui::Frame::new()
                    .fill(v(ui, "content-bg"))
                    .stroke(egui::Stroke::new(1.0, v(ui, "ctrl-divider")))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .shadow(egui::Shadow { offset: [0, 1], blur: 2, spread: 0, color: egui::Color32::from_black_alpha(8) })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        super::log_table::label_preview(ui, LabelPrefs::of(s));
                    });
            },
        );
    });
}

/// Title with a gray line under it, left of a setting's control.
fn setting_title(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(title).strong().size(13.0).color(v(ui, "text-primary")));
        caption(ui, sub);
    });
}

/// One setting: title on the left, control on the right.
fn setting_row(ui: &mut egui::Ui, title: &str, sub: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        setting_title(ui, title, sub);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

fn setting_card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        add(ui);
    });
}

/// Number box in the code font.
fn number(ui: &mut egui::Ui, width: f32, value: egui::DragValue, hint: &str) {
    ui.scope(|ui| {
        ui.style_mut().override_font_id = Some(egui::FontId::monospace(12.0));
        ui.spacing_mut().interact_size = egui::vec2(width, CONTROL_H);
        ui.add(value).on_hover_text(hint);
    });
}

fn general_card(ui: &mut egui::Ui, s: &mut Settings) {
    setting_card(ui, |ui| {
        setting_row(ui, "Recent folders", "Recent repository history limit", |ui| {
            number(ui, 52.0, egui::DragValue::new(&mut s.recent_limit).range(1..=30), "How many recently opened folders are remembered and listed (1-30).");
        });
        hairline(ui);
        ui.add_space(8.0);
        setting_row(ui, "Output", "Git command log", |ui| {
            check(ui, &mut s.verbose_git, "Verbose git output")
                .on_hover_text("Log every git command the app runs, with its output, in the Output panel. Operations that run several commands are wrapped in BEGIN / END.");
        });
    });
}

fn file_limit_card(ui: &mut egui::Ui, s: &mut Settings) {
    setting_card(ui, |ui| {
        setting_row(ui, "File size limit", "Largest file the file editor opens", |ui| {
            let value = egui::DragValue::new(&mut s.max_open_mb).range(super::folder_panel::MAX_OPEN_MB).speed(0.05).suffix(" MB");
            number(ui, 64.0, value, "Larger files offer to open in their default app instead (1-20 MB). Big files can make the editor slow.");
        });
    });
}

fn merge_card(ui: &mut egui::Ui, s: &mut Settings) {
    setting_card(ui, |ui| {
        setting_row(ui, "Merge", "Auto-resolve clean hunks", |ui| {
            check(ui, &mut s.merge_auto_apply, "Automatically apply non-conflicting changes");
        });
    });
}

/// Default pull strategy: the checked ones are offered in every Pull menu.
fn pull_card(ui: &mut egui::Ui, s: &mut Settings) {
    card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        setting_title(ui, "Pull strategy", "One checked: Pull always uses it. Several checked: Pull menus offer only those.");
        ui.add_space(10.0);
        let checked = [s.pull_merge, s.pull_rebase, s.pull_ff].iter().filter(|b| **b).count();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            for (value, label) in [(&mut s.pull_merge, "Merge"), (&mut s.pull_rebase, "Rebase"), (&mut s.pull_ff, "Fast-Forward")] {
                // At least one strategy must stay checked.
                let was = *value;
                check(ui, value, label);
                if was && checked == 1 {
                    *value = true;
                }
            }
        });
    });
}

/// Restores every preference shown here (keeps recents, favorites, filters and layout).
fn reset_defaults(s: &mut Settings) {
    let d = Settings::default();
    s.appearance = d.appearance;
    s.light_scheme = d.light_scheme;
    s.dark_scheme = d.dark_scheme;
    s.editor_light_scheme = d.editor_light_scheme;
    s.editor_dark_scheme = d.editor_dark_scheme;
    s.ui_font = d.ui_font;
    s.ui_font_size = d.ui_font_size;
    s.ui_font_weight = d.ui_font_weight;
    s.text_hinting = d.text_hinting;
    s.text_subpixel = d.text_subpixel;
    s.diff_font_size = d.diff_font_size;
    s.editor_font = d.editor_font;
    s.editor_syntax = d.editor_syntax;
    s.max_open_mb = d.max_open_mb;
    s.diff_marks = d.diff_marks;
    s.side_by_side = d.side_by_side;
    s.sort_topo = d.sort_topo;
    s.label_position = d.label_position;
    s.label_style = d.label_style;
    s.tag_position = d.tag_position;
    s.tag_style = d.tag_style;
    s.ref_columns = d.ref_columns;
    s.branch_click_split = d.branch_click_split;
    s.split_orientation = d.split_orientation;
    s.recent_limit = d.recent_limit;
    s.merge_auto_apply = d.merge_auto_apply;
    s.pull_merge = d.pull_merge;
    s.pull_rebase = d.pull_rebase;
    s.pull_ff = d.pull_ff;
    s.verbose_git = d.verbose_git;
}

fn snapshot(s: &Settings) -> impl PartialEq {
    (
        (s.appearance, s.light_scheme.clone(), s.dark_scheme.clone()),
        (s.ui_font.clone(), s.ui_font_size, s.text_hinting, s.text_subpixel, s.ui_font_weight),
        (s.diff_font_size, s.diff_marks, s.sort_topo, s.side_by_side, s.recent_limit),
        (s.merge_auto_apply, s.label_position, s.label_style, s.branch_click_split, s.split_orientation),
        (s.pull_merge, s.pull_rebase, s.pull_ff, s.verbose_git),
        (s.tag_position, s.tag_style, s.ref_columns),
        (s.editor_light_scheme.clone(), s.editor_dark_scheme.clone(), s.editor_font.clone(), s.editor_syntax, s.max_open_mb),
    )
}

/// Sidebar entry: icon and label on a full-width row, raised when selected.
fn nav_item(ui: &mut egui::Ui, icon: &str, tint: &str, label: &str, on: bool) -> egui::Response {
    let d = dark(ui);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    let p = ui.painter();
    if on {
        if crate::theme::css::palette(d).shadow {
            let c = egui::Color32::from_black_alpha(if d { 115 } else { 23 });
            p.add(egui::Shadow { offset: [0, 1], blur: 3, spread: 0, color: c }.as_shape(r, 8));
        }
        let ring = if d { egui::Color32::TRANSPARENT } else { egui::Color32::from_black_alpha(15) };
        p.rect(r, 8.0, v(ui, "seg-active-bg"), egui::Stroke::new(1.0, ring), egui::StrokeKind::Outside);
    } else if resp.hovered() {
        p.rect_filled(r, 8.0, v(ui, "sidebar-hover"));
    }
    // Icons differ in width: center them in a fixed slot so the labels line up.
    p.text(egui::pos2(r.left() + 18.0, r.center().y), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(12.0), v(ui, tint));
    let color = if on { v(ui, "text-primary") } else { v(ui, "seg-inactive-text") };
    let g = p.layout_no_wrap(label.to_string(), egui::FontId::proportional(12.5), color);
    let pos = egui::pos2(r.left() + 34.0, r.center().y - g.size().y / 2.0);
    p.galley(pos, g.clone(), color);
    if on {
        p.galley(pos + egui::vec2(0.35, 0.0), g, color);
    }
    resp
}

/// Shows the window; returns true when any setting changed (already saved).
pub fn show(ctx: &egui::Context, open: &mut bool, s: &mut Settings) -> bool {
    let before = snapshot(s);
    let tab_id = egui::Id::NULL.with("settings_tab");
    let mut tab: Tab = ctx.data(|d| d.get_temp(tab_id)).unwrap_or_default();
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::ZERO).corner_radius(egui::CornerRadius::same(16));
    let modal = egui::Modal::new(egui::Id::NULL.with("settings_modal")).frame(frame).show(ctx, |ui| {
        let width = (ctx.content_rect().width() - 80.0).clamp(560.0, 1020.0);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        // Header (title, close) on the toolbar tint.
        let head = egui::Frame::new()
            .fill(v(ui, "toolbar-bg"))
            .corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 })
            .inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 12 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(RichText::new("Settings").strong().size(14.0).color(v(ui, "text-primary")));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close = egui::Button::new(RichText::new("\u{f00d}").size(13.0).color(v(ui, "text-secondary")))
                            .frame_when_inactive(false)
                            .corner_radius(6.0)
                            .min_size(egui::vec2(24.0, 24.0));
                        if ui.add(close).on_hover_text("Close Settings (Esc)").clicked() {
                            *open = false;
                        }
                    });
                });
            })
            .response
            .rect;
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, egui::Stroke::new(1.0, v(ui, "toolbar-border")));
        // Body: categories on the left, the selected page on the right. One height for every page.
        let body_h = (ctx.content_rect().height() - 200.0).clamp(240.0, 560.0);
        let (body, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), body_h), egui::Sense::hover());
        let (side, page) = body.split_left_right_at_x(body.left() + SIDEBAR_W);
        ui.painter().rect_filled(side, 0.0, v(ui, "sidebar-bg"));
        ui.painter().rect_filled(page, 0.0, v(ui, "content-bg"));
        ui.painter().vline(side.right() - 0.5, side.y_range(), egui::Stroke::new(1.0, v(ui, "sidebar-border")));
        let mut nav = ui.new_child(egui::UiBuilder::new().id_salt("settings_nav").max_rect(side.shrink(10.0)));
        nav.spacing_mut().item_spacing.y = 4.0;
        for (t, icon, tint, label) in TABS {
            if nav_item(&mut nav, icon, tint, label, tab == t).clicked() {
                tab = t;
            }
        }
        let mut content = ui.new_child(egui::UiBuilder::new().id_salt("settings_page").max_rect(page));
        // A scroll position per page.
        egui::ScrollArea::vertical().id_salt(tab as u8).auto_shrink(false).show(&mut content, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 16.0;
                ui.spacing_mut().interact_size.y = CONTROL_H;
                match tab {
                    Tab::General => general_card(ui, s),
                    Tab::Appearance => {
                        appearance_card(ui, s);
                        typography_card(ui, s);
                    }
                    Tab::Editor => {
                        editor_card(ui, s);
                        file_limit_card(ui, s);
                    }
                    Tab::History => history_card(ui, s),
                    Tab::Diff => {
                        diff_card(ui, s);
                        merge_card(ui, s);
                    }
                    Tab::Pull => pull_card(ui, s),
                }
            });
        });
        // Footer on the status-bar tint.
        let foot = egui::Frame::new()
            .fill(v(ui, "status-bg"))
            .corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 })
            .inner_margin(egui::Margin::symmetric(20, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ctrl_button(ui, "Reset Defaults", egui::vec2(112.0, CONTROL_H)).clicked() {
                        reset_defaults(s);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let done = egui::Button::new(RichText::new("Done").size(12.5).strong().color(egui::Color32::WHITE))
                            .fill(crate::theme::sys::accent(dark(ui)))
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(6.0)
                            .min_size(egui::vec2(64.0, CONTROL_H));
                        if ui.add(done).clicked() {
                            *open = false;
                        }
                        ui.label(RichText::new("Changes apply immediately").size(11.5).color(v(ui, "text-muted")));
                    });
                });
            })
            .response
            .rect;
        ui.painter().hline(foot.x_range(), foot.top() + 0.5, egui::Stroke::new(1.0, v(ui, "toolbar-border")));
    });
    ctx.data_mut(|d| d.insert_temp(tab_id, tab));
    if modal.should_close() {
        *open = false;
    }
    let changed = before != snapshot(s);
    if changed {
        // Scheme changes are applied after this returns; draw them on the next frame.
        ctx.request_repaint();
        s.trim_recent();
        s.save();
    }
    changed
}
