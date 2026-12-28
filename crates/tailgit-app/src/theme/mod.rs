//! Apple Human Interface Guidelines styling for egui.
//!
//! - Interface font Inter (bundled; System/SF Pro selectable) and SF Mono with the macOS type ramp: 13pt body,
//!   11pt small, 10pt caption, 15pt headline.
//! - macOS semantic system colors for light and dark appearances
//!   (accent = systemBlue, labels, separators, window/control backgrounds).
//! - Control metrics: 6pt control corners, 10pt window/popover corners,
//!   soft layered shadows, 8pt spacing grid, 22pt min control height.
//! - Follows the system appearance (light/dark) automatically.
//! - Colors come from CSS-variable schemes (see [`css`]): one light and one dark scheme are active.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Theme, Vec2, Visuals,
};

pub mod css;

/// Semantic accent colors of the active color scheme (light, dark).
pub mod sys {
    use eframe::egui::Color32;

    fn c(dark: bool, key: &str) -> Color32 {
        super::css::palette(dark).color(key)
    }

    pub fn blue(dark: bool) -> Color32 { c(dark, "blue") }
    pub fn green(dark: bool) -> Color32 { c(dark, "green") }
    pub fn red(dark: bool) -> Color32 { c(dark, "red") }
    pub fn orange(dark: bool) -> Color32 { c(dark, "orange") }
    pub fn yellow(dark: bool) -> Color32 { c(dark, "yellow") }
    pub fn purple(dark: bool) -> Color32 { c(dark, "purple") }
    pub fn teal(dark: bool) -> Color32 { c(dark, "teal") }
    pub fn indigo(dark: bool) -> Color32 { c(dark, "indigo") }
    #[allow(dead_code)]
    pub fn gray(dark: bool) -> Color32 { c(dark, "gray") }
    pub fn accent(dark: bool) -> Color32 { c(dark, "accent") }
}

/// A color of the active scheme by variable name (without `--`).
pub fn var(dark: bool, key: &str) -> Color32 {
    css::palette(dark).color(key)
}

/// Font family of code views; registered by `install_fonts`.
pub const EDITOR_FAMILY: &str = "editor";

pub fn install(ctx: &egui::Context, settings: &crate::settings::Settings) {
    css::select(&settings.light_scheme, &settings.dark_scheme, &settings.editor_light_scheme, &settings.editor_dark_scheme, false);
    install_fonts(ctx, &settings.ui_font, settings.ui_font_weight, &settings.editor_font);
    apply_font_size(ctx, settings.ui_font_size);
    apply_text_options(ctx, settings.text_hinting, settings.text_subpixel);
    apply_appearance(ctx, settings.appearance);
}

pub fn apply_text_options(ctx: &egui::Context, hinting: bool, subpixel: bool) {
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |s| {
            s.visuals.text_options.font_hinting = hinting;
            s.visuals.text_options.subpixel_binning = subpixel;
        });
    }
}

/// Re-selects the color schemes (optionally re-reading the themes folder) and rebuilds both styles.
pub fn apply_schemes(ctx: &egui::Context, settings: &crate::settings::Settings, reload: bool) {
    css::select(&settings.light_scheme, &settings.dark_scheme, &settings.editor_light_scheme, &settings.editor_dark_scheme, reload);
    apply_font_size(ctx, settings.ui_font_size);
    apply_text_options(ctx, settings.text_hinting, settings.text_subpixel);
}

pub fn apply_font_size(ctx: &egui::Context, size: f32) {
    ctx.set_style_of(Theme::Light, style(false, size));
    ctx.set_style_of(Theme::Dark, style(true, size));
}

/// Sorted family names of every installed font (plus the bundled/system entries).
pub fn system_families() -> &'static [String] {
    static FAMILIES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut names: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names.retain(|n| !n.starts_with('.') && n != "Inter" && n != "System");
        names
    })
}

/// Sorted family names of the installed monospace fonts.
pub fn monospace_families() -> &'static [String] {
    static FAMILIES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut names: Vec<String> =
            db.faces().filter(|f| f.monospaced).filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names.retain(|n| !n.starts_with('.') && n != "System");
        names
    })
}

fn load_family(name: &str) -> Option<FontData> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let q = fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() };
    let id = db.query(&q)?;
    db.with_face_data(id, |data, index| {
        let mut fd = FontData::from_owned(data.to_vec());
        fd.index = index;
        fd
    })
}

pub fn apply_appearance(ctx: &egui::Context, a: crate::settings::Appearance) {
    use crate::settings::Appearance;
    ctx.set_theme(match a {
        Appearance::System => egui::ThemePreference::System,
        Appearance::Light => egui::ThemePreference::Light,
        Appearance::Dark => egui::ThemePreference::Dark,
    });
}

fn load(path: &str) -> Option<FontData> {
    std::fs::read(path).ok().map(FontData::from_owned)
}

pub fn install_fonts(ctx: &egui::Context, ui_font: &str, weight: f32, editor_font: &str) {
    let mut fonts = FontDefinitions::default();
    // Inter (SIL OFL 1.1) is bundled; "System" is SF Pro; anything else is an installed family.
    let system = || load("/System/Library/Fonts/SFNS.ttf").or_else(|| load("/System/Library/Fonts/HelveticaNeue.ttc"));
    let sans = match ui_font {
        "Inter" => Some(FontData::from_static(include_bytes!("../../assets/Inter.ttf"))),
        "System" => system(),
        name => load_family(name),
    }
    .or_else(|| Some(FontData::from_static(include_bytes!("../../assets/Inter.ttf"))))
    .map(|mut f| {
        // Variable fonts (Inter, SF) honor the weight axis; static fonts ignore it.
        f.tweak.coords = egui::epaint::text::VariationCoords::new([("wght", weight.clamp(100.0, 900.0))]);
        f
    });
    let mono = load("/System/Library/Fonts/SFNSMono.ttf")
        .or_else(|| load("/System/Library/Fonts/Menlo.ttc"));
    if let Some(f) = sans {
        fonts.font_data.insert("system".into(), Arc::new(f));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
    }
    if let Some(f) = mono {
        fonts.font_data.insert("system-mono".into(), Arc::new(f));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "system-mono".into());
    }
    // Font Awesome 5 Free Solid (SIL OFL 1.1): icon glyphs in the Private Use Area.
    fonts.font_data.insert(
        "fa".into(),
        Arc::new(FontData::from_static(include_bytes!("../../assets/fa-solid-900.ttf"))),
    );
    // First in the chain: SF Pro also has legacy glyphs in the PUA (e.g. U+F002
    // is an "fl" ligature), which would otherwise shadow the icons. Font Awesome
    // only covers PUA codepoints, so regular text still falls through to SF.
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(fam).or_default().insert(0, "fa".into());
    }
    // Code views: the chosen face first, then everything the monospace family offers.
    let mut editor = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    if let Some(f) = Some(editor_font).filter(|n| *n != "System").and_then(load_family) {
        fonts.font_data.insert("editor-face".into(), Arc::new(f));
        // After "fa", which has to stay first for the icons.
        editor.insert(1.min(editor.len()), "editor-face".into());
    }
    fonts.families.insert(FontFamily::Name(EDITOR_FAMILY.into()), editor);
    ctx.set_fonts(fonts);
}

fn style(dark: bool, size: f32) -> egui::Style {
    let mut s = egui::Style {
        // macOS type ramp (points).
        text_styles: BTreeMap::from([
            (TextStyle::Heading, FontId::proportional(size + 2.0)),
            (TextStyle::Body, FontId::proportional(size)),
            (TextStyle::Button, FontId::proportional(size)),
            (TextStyle::Small, FontId::proportional((size - 2.0).max(8.0))),
            (TextStyle::Monospace, FontId::monospace(size - 1.0)),
        ]),
        ..Default::default()
    };

    // 8pt grid.
    let sp = &mut s.spacing;
    sp.item_spacing = Vec2::new(8.0, 6.0);
    sp.button_padding = Vec2::new(10.0, 3.0);
    sp.interact_size = Vec2::new(24.0, 22.0);
    sp.window_margin = Margin::same(16);
    sp.menu_margin = Margin::same(10);
    sp.indent = 16.0;
    sp.icon_spacing = 6.0;

    s.visuals = visuals(dark);
    s
}

fn visuals(dark: bool) -> Visuals {
    let p = css::palette(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let accent = p.color("accent");

    let (window_bg, panel_bg) = (p.color("window-bg"), p.color("chrome-bg"));
    let (control, control_hover, control_press) = (p.color("ctrl-bg"), p.color("ctrl-hover"), p.color("ctrl-press"));
    let label = p.color("text-primary");
    let separator = p.color("border");
    let control_border = p.color("ctrl-border");

    v.panel_fill = panel_bg;
    v.window_fill = p.color("popover-bg");
    v.extreme_bg_color = p.color("input-bg");
    v.text_edit_bg_color = Some(p.color("input-bg"));
    v.faint_bg_color = p.color("row-hover");
    v.code_bg_color = p.color("code-bg");
    v.hyperlink_color = accent;
    v.warn_fg_color = p.color("orange");
    v.error_fg_color = p.color("red");
    v.weak_text_alpha = 0.55;

    v.selection.bg_fill = p.color("selection");
    v.selection.stroke = Stroke::new(1.0, if dark { label } else { accent });

    // Windows, popovers and menus: rounded, soft shadow (off when `--ctrl-shadow: none`).
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    v.window_stroke = Stroke::new(1.0, p.color("popover-border"));
    let shadow = if p.shadow { p.color("shadow") } else { Color32::TRANSPARENT };
    v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: shadow };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: shadow };
    v.window_highlight_topmost = false;

    let r = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = window_bg;
    w.noninteractive.weak_bg_fill = window_bg;
    w.noninteractive.bg_stroke = Stroke::new(1.0, separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, label);
    w.noninteractive.corner_radius = r;

    let ctrl_text = p.color("ctrl-text");
    for (wv, fill) in [
        (&mut w.inactive, control),
        (&mut w.hovered, control_hover),
        (&mut w.active, control_press),
        (&mut w.open, control_press),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, control_border);
        wv.fg_stroke = Stroke::new(1.0, ctrl_text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    // Press feedback is instant and subtle (HIG: respond on press).
    w.active.fg_stroke = Stroke::new(1.0, label);

    v.striped = true;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;
    v.slider_trailing_fill = true;
    v.interact_cursor = None; // macOS uses the arrow cursor on controls
    v
}

/// Fill of an island (rounded content card).
pub fn island_color(dark: bool) -> Color32 {
    var(dark, "content-bg")
}

/// Raised surface inside an island (cards, chips).
pub fn elevated(dark: bool) -> Color32 {
    var(dark, "elevated-bg")
}

/// Background of toolbar pills (segmented control, sync cluster).
pub fn pill_bg(dark: bool) -> Color32 {
    var(dark, "seg-track-bg")
}

/// Selected segment / pressed pill button.
pub fn pill_active(dark: bool) -> Color32 {
    var(dark, "seg-active-bg")
}

/// Hairline border around pills and cards.
pub fn border(dark: bool) -> Color32 {
    var(dark, "border")
}

/// Flat content pane (prototype layout): panes sit edge to edge, separated by panel hairlines.
/// `_outer` is kept for call sites written for the old gapped "islands" layout and is ignored.
pub fn island(dark: bool, _outer: (i8, i8, i8, i8)) -> egui::Frame {
    egui::Frame::new().fill(island_color(dark)).inner_margin(Margin::same(8))
}

/// Edge-to-edge content pane without padding (commit log: filter bar and table run full width).
pub fn flat(dark: bool) -> egui::Frame {
    egui::Frame::new().fill(island_color(dark))
}

/// Frame for chrome bars (toolbar, status bar) that sit directly on the gap.
pub fn chrome(dark: bool) -> egui::Frame {
    egui::Frame::new().fill(var(dark, "status-bg")).inner_margin(Margin::symmetric(14, 0))
}
