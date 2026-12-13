//! Preferences window (Cmd+,), modeled on Fork's General tab.

use eframe::egui::{self, RichText};

use crate::settings::{Appearance, LabelPosition, LabelStyle, Settings, SplitOrientation};

/// Egui temp-data keys read by the diff view.
pub const DIFF_FONT_SIZE: &str = "diff_font_size";
pub const DIFF_MARKS: &str = "diff_marks";
pub const LABEL_POSITION: &str = "label_position";
pub const LABEL_STYLE: &str = "label_style";

/// Pushes diff preferences to where the renderers read them.
pub fn publish(ctx: &egui::Context, s: &Settings) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::NULL.with(DIFF_FONT_SIZE), s.diff_font_size);
        d.insert_temp(egui::Id::NULL.with(DIFF_MARKS), s.diff_marks);
        d.insert_temp(egui::Id::NULL.with(LABEL_POSITION), s.label_position);
        d.insert_temp(egui::Id::NULL.with(LABEL_STYLE), s.label_style);
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Appearance,
    History,
    Other,
}

const TABS: [(Tab, &str, &str); 3] = [
    (Tab::Appearance, "\u{f53f}", "Appearance"),
    (Tab::History, "\u{f1da}", "History & Graph"),
    (Tab::Other, "\u{f15c}", "Diff, General & Merge"),
];

/// Height shared by every button, combo box and stepper in the window.
const CONTROL_H: f32 = 30.0;

fn dark(ui: &egui::Ui) -> bool {
    ui.visuals().dark_mode
}

/// Small gray caption above a control.
fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(crate::theme::var(dark(ui), "text-muted")));
}

/// Rounded bordered card with a title row (title left, hint right) and a hairline under it.
fn card(ui: &mut egui::Ui, title: &str, hint: &str, add: impl FnOnce(&mut egui::Ui)) {
    let d = dark(ui);
    egui::Frame::new()
        .fill(crate::theme::var(d, "content-bg"))
        .stroke(egui::Stroke::new(1.0, crate::theme::border(d)))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong().size(ui.style().text_styles[&egui::TextStyle::Body].size + 1.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(hint).small().color(crate::theme::var(d, "text-muted")));
                });
            });
            ui.add_space(2.0);
            ui.separator();
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
}

/// iOS-style segmented control.
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    let d = dark(ui);
    egui::Frame::new()
        .fill(crate::theme::pill_bg(d))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (v, label) in options {
                    let on = *value == *v;
                    let text = RichText::new(*label).color(if on {
                        crate::theme::var(d, "text-primary")
                    } else {
                        crate::theme::var(d, "text-secondary")
                    });
                    let text = if on { text.strong() } else { text };
                    let mut b = egui::Button::new(text).corner_radius(egui::CornerRadius::same(6)).min_size(egui::vec2(0.0, CONTROL_H - 6.0));
                    b = if on {
                        b.fill(crate::theme::pill_active(d)).stroke(egui::Stroke::new(1.0, crate::theme::border(d)))
                    } else {
                        b.fill(egui::Color32::TRANSPARENT).stroke(egui::Stroke::NONE)
                    };
                    if ui.add(b).clicked() {
                        *value = *v;
                    }
                }
            });
        });
}

/// `−  12.0 pt  +` stepper.
fn stepper(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    let d = dark(ui);
    egui::Frame::new()
        .fill(crate::theme::var(d, "ctrl-bg"))
        .stroke(egui::Stroke::new(1.0, crate::theme::var(d, "ctrl-border")))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(4, 0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().interact_size.y = CONTROL_H - 2.0;
                if ui.add(egui::Button::new("−").frame(false)).clicked() {
                    *value = (*value - 0.5).max(*range.start());
                }
                ui.add(egui::DragValue::new(value).range(range.clone()).speed(0.1).suffix(" pt").custom_formatter(|v, _| format!("{v:.1}")));
                if ui.add(egui::Button::new("+").frame(false)).clicked() {
                    *value = (*value + 0.5).min(*range.end());
                }
            });
        });
}

/// Two equal columns.
fn columns2(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.columns(2, |c| {
        c[0].vertical(left);
        c[1].vertical(right);
    });
}

fn combo_full(id: impl std::hash::Hash + std::fmt::Debug, selected: impl Into<egui::WidgetText>, width: f32) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id).selected_text(selected).width(width)
}

fn appearance_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Theme & Color Scheme", "Live sync", |ui| {
        ui.horizontal(|ui| {
            ui.label("Theme");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Listed reversed: the right-to-left layout flips them to System, Light, Dark.
                let mut v = s.appearance;
                ui.horizontal(|ui| segmented(ui, &mut v, &[(Appearance::Dark, "Dark"), (Appearance::Light, "Light"), (Appearance::System, "System")]));
                s.appearance = v;
            });
        });
        let registry = crate::theme::css::registry();
        let w = (ui.available_width() - 16.0) / 2.0;
        ui.columns(2, |c| {
            for (ui, (label, is_dark)) in c.iter_mut().zip([("Light scheme", false), ("Dark scheme", true)]) {
                caption(ui, label);
                let current = if is_dark { &mut s.dark_scheme } else { &mut s.light_scheme };
                let shown = if is_dark { current.clone() } else { format!("{current} Light") };
                combo_full(("scheme", is_dark), shown, w - 8.0).show_ui(ui, |ui| {
                    for scheme in registry.names(is_dark) {
                        let text = if scheme.builtin { scheme.name.clone() } else { format!("{} (custom)", scheme.name) };
                        ui.selectable_value(current, scheme.name.clone(), text);
                    }
                });
            }
        });
        caption(ui, "Custom themes");
        ui.columns(4, |c| {
            let full = |ui: &egui::Ui| egui::vec2(ui.available_width(), CONTROL_H);
            let sz = full(&c[0]);
            if c[0].add(egui::Button::new("Import…").min_size(sz)).on_hover_text("Add a .css file of --variables to the themes folder").clicked() {
                if let Some(file) = rfd::FileDialog::new().add_filter("CSS theme", &["css"]).pick_file() {
                    match crate::theme::css::import(&file) {
                        Ok(_) => crate::theme::apply_schemes(c[0].ctx(), s, true),
                        Err(e) => { c[0].ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("theme_error"), e)); }
                    }
                }
            }
            if c[1].add(egui::Button::new("Reload").min_size(sz)).on_hover_text("Re-read the themes folder").clicked() {
                crate::theme::apply_schemes(c[1].ctx(), s, true);
            }
            if c[2].add(egui::Button::new("Open folder").min_size(sz)).clicked() {
                if let Some(dir) = crate::theme::css::user_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("open").arg(&dir).spawn();
                }
            }
            let (light, dark_name) = (s.light_scheme.clone(), s.dark_scheme.clone());
            let export = c[3].add(egui::Button::new("Export…").min_size(sz)).on_hover_text("Save the selected light or dark scheme as a .css theme file");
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
            });
        });
        let err: Option<String> = ui.ctx().data(|d| d.get_temp(egui::Id::NULL.with("theme_error")));
        for e in err.iter().chain(registry.errors.iter()).take(4) {
            ui.label(RichText::new(e).small().color(crate::theme::sys::red(dark(ui))));
        }
    });
}

fn typography_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Typography & Text Rendering", "UI & Diff", |ui| {
        columns2(
            ui,
            |ui| {
                caption(ui, "Interface font");
                let filter_id = egui::Id::NULL.with("font_filter");
                combo_full(
                    "ui_font",
                    match s.ui_font.as_str() {
                        "Inter" => "Inter (bundled)",
                        "System" => "System (SF Pro)",
                        n => n,
                    },
                    ui.available_width() - 8.0,
                )
                .height(320.0)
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
            },
            |ui| {
                caption(ui, "UI Font size");
                stepper(ui, &mut s.ui_font_size, 10.0..=20.0);
            },
        );
        columns2(
            ui,
            |ui| {
                ui.checkbox(&mut s.text_hinting, "Sharp text (hinting)")
                    .on_hover_text("Snap glyph outlines to the pixel grid for crisper text.");
            },
            |ui| {
                ui.checkbox(&mut s.text_subpixel, "Sub-pixel positioning")
                    .on_hover_text("Smoother letter spacing, but text looks slightly blurrier.");
            },
        );
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Diff View:").strong());
            stepper(ui, &mut s.diff_font_size, 9.0..=24.0);
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.diff_marks, "Show -+ marks");
            ui.add_space(12.0);
            ui.checkbox(&mut s.side_by_side, "Side-by-side");
        });
    });
}

fn history_card(ui: &mut egui::Ui, s: &mut Settings) {
    card(ui, "Commit History & Branch Graph", "Interactive graph preview", |ui| {
        ui.columns(2, |c| {
            {
                let ui = &mut c[0];
                ui.horizontal(|ui| {
                    ui.label("Sort commits");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.horizontal(|ui| segmented(ui, &mut s.sort_topo, &[(false, "By date"), (true, "Topologically")]));
                    });
                });
                let w = ui.available_width();
                ui.columns(2, |cc| {
                    caption(&mut cc[0], "Branch labels");
                    combo_full("label_position", LabelPosition::ALL.iter().find(|(v, _)| *v == s.label_position).map_or("", |(_, n)| *n), w / 2.0 - 12.0)
                        .show_ui(&mut cc[0], |ui| {
                            for (v, name) in LabelPosition::ALL {
                                ui.selectable_value(&mut s.label_position, v, name);
                            }
                        });
                    caption(&mut cc[1], "Label style");
                    combo_full("label_style", LabelStyle::ALL.iter().find(|(v, _)| *v == s.label_style).map_or("", |(_, n)| *n), w / 2.0 - 12.0)
                        .show_ui(&mut cc[1], |ui| {
                            for (v, name) in LabelStyle::ALL {
                                ui.selectable_value(&mut s.label_style, v, name);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.branch_click_split, "Open split panel on branch click")
                        .on_hover_text("Clicking a branch in the sidebar shows its history next to the current checkout.");
                    if s.branch_click_split {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                segmented(ui, &mut s.split_orientation, &[(SplitOrientation::Horizontal, "\u{f0c9}  Horizontal"), (SplitOrientation::Vertical, "\u{f0db}  Vertical")])
                            });
                        });
                    }
                });
            }
            {
                let ui = &mut c[1];
                ui.horizontal(|ui| {
                    caption(ui, "Live Graph Preview");
                    if s.branch_click_split {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let o = if s.split_orientation == SplitOrientation::Horizontal { "Horizontal" } else { "Vertical" };
                            ui.label(RichText::new(format!("Split: {o}")).monospace().color(crate::theme::sys::accent(dark(ui))));
                        });
                    }
                });
                let d = dark(ui);
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, crate::theme::border(d)))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        super::log_table::label_preview(ui, s.label_position, s.label_style);
                    });
            }
        });
    });
}

fn general_card(ui: &mut egui::Ui, s: &mut Settings) {
    let d = dark(ui);
    egui::Frame::new()
        .fill(crate::theme::var(d, "content-bg"))
        .stroke(egui::Stroke::new(1.0, crate::theme::border(d)))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            columns2(
                ui,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("General").strong());
                            caption(ui, "Recent repository history limit");
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::DragValue::new(&mut s.recent_limit).range(1..=30))
                                .on_hover_text("How many recently opened folders are remembered and listed (1-30).");
                            ui.label("Recent folders:");
                        });
                    });
                },
                |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Merge").strong());
                            caption(ui, "Auto-resolve clean hunks");
                        });
                        ui.add_space(12.0);
                        ui.checkbox(&mut s.merge_auto_apply, "Automatically apply non-conflicting changes");
                    });
                },
            );
        });
}

/// Restores every preference shown here (keeps recents, favorites, filters and layout).
fn reset_defaults(s: &mut Settings) {
    let d = Settings::default();
    s.appearance = d.appearance;
    s.light_scheme = d.light_scheme;
    s.dark_scheme = d.dark_scheme;
    s.ui_font = d.ui_font;
    s.ui_font_size = d.ui_font_size;
    s.ui_font_weight = d.ui_font_weight;
    s.text_hinting = d.text_hinting;
    s.text_subpixel = d.text_subpixel;
    s.diff_font_size = d.diff_font_size;
    s.diff_marks = d.diff_marks;
    s.side_by_side = d.side_by_side;
    s.sort_topo = d.sort_topo;
    s.label_position = d.label_position;
    s.label_style = d.label_style;
    s.branch_click_split = d.branch_click_split;
    s.split_orientation = d.split_orientation;
    s.recent_limit = d.recent_limit;
    s.merge_auto_apply = d.merge_auto_apply;
}

fn snapshot(s: &Settings) -> impl PartialEq {
    (
        (s.appearance, s.light_scheme.clone(), s.dark_scheme.clone()),
        (s.ui_font.clone(), s.ui_font_size, s.text_hinting, s.text_subpixel, s.ui_font_weight),
        (s.diff_font_size, s.diff_marks, s.sort_topo, s.side_by_side, s.recent_limit),
        (s.merge_auto_apply, s.label_position, s.label_style, s.branch_click_split, s.split_orientation),
    )
}

/// Shows the window; returns true when any setting changed (already saved).
pub fn show(ctx: &egui::Context, open: &mut bool, s: &mut Settings) -> bool {
    let before = snapshot(s);
    let tab_id = egui::Id::NULL.with("settings_tab");
    let mut tab: Tab = ctx.data(|d| d.get_temp(tab_id)).unwrap_or_default();
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::ZERO).corner_radius(egui::CornerRadius::same(16));
    let modal = egui::Modal::new(egui::Id::NULL.with("settings_modal")).frame(frame).show(ctx, |ui| {
        let width = (ctx.content_rect().width() - 80.0).clamp(560.0, 920.0);
        ui.set_width(width);
        let d = dark(ui);
        // Header: title, layout badge, close; then tabs.
        egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 12 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Settings").strong());
                let o = if s.split_orientation == SplitOrientation::Horizontal { "Horizontal Layout" } else { "Vertical Layout" };
                egui::Frame::new().fill(crate::theme::pill_bg(d)).corner_radius(egui::CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.label(RichText::new(o).small().color(crate::theme::var(d, "text-secondary")));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new("\u{f00d}").frame(false)).on_hover_text("Close").clicked() {
                        *open = false;
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (t, icon, label) in TABS {
                    let on = tab == t;
                    let text = RichText::new(format!("{icon}  {label}")).color(if on { crate::theme::var(d, "text-primary") } else { crate::theme::var(d, "text-secondary") });
                    let text = if on { text.strong() } else { text };
                    let mut b = egui::Button::new(text).min_size(egui::vec2(0.0, 32.0)).corner_radius(egui::CornerRadius::same(8));
                    b = if on {
                        b.fill(crate::theme::var(d, "ctrl-bg")).stroke(egui::Stroke::new(1.0, crate::theme::border(d)))
                    } else {
                        b.frame(false)
                    };
                    if ui.add(b).clicked() {
                        tab = t;
                    }
                }
            });
        });
        ui.separator();
        // Body.
        let max_h = (ctx.content_rect().height() - 220.0).max(240.0);
        egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 16.0;
                ui.spacing_mut().interact_size.y = CONTROL_H;
                match tab {
                    Tab::Appearance => {
                        appearance_card(ui, s);
                        typography_card(ui, s);
                    }
                    Tab::History => history_card(ui, s),
                    Tab::Other => general_card(ui, s),
                }
            });
        });
        ui.separator();
        // Footer.
        egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 8, bottom: 16 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("Reset Defaults").min_size(egui::vec2(0.0, CONTROL_H))).clicked() {
                    reset_defaults(s);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let done = egui::Button::new(RichText::new("Done").strong().color(egui::Color32::WHITE))
                        .fill(crate::theme::sys::accent(d))
                        .min_size(egui::vec2(96.0, CONTROL_H));
                    if ui.add(done).clicked() {
                        *open = false;
                    }
                    ui.label(RichText::new("Changes apply immediately").color(crate::theme::var(d, "text-muted")));
                });
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(tab_id, tab));
    if modal.should_close() {
        *open = false;
    }
    let changed = before != snapshot(s);
    if changed {
        s.trim_recent();
        s.save();
    }
    changed
}
