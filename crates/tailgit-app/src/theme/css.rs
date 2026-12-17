//! CSS-variable color schemes.
//!
//! A scheme is a `.css` file of custom properties (`--accent: #007aff;`) plus
//! `/* @name: ... */` and `/* @mode: light|dark */` header comments. Built-in
//! schemes live in `assets/themes/`; users add their own by dropping a file in
//! `<config dir>/themes/`. Missing variables fall back to the default scheme of
//! the same mode (Crisp / Modern).
//!
//! Files with `/* @kind: editor */` are editor schemes (merge window, file
//! editor): `--editor-*`, `--syntax-*` and `--merge-*` variables, falling back
//! to IntelliJ Light / Darcula. The editor scheme name [`EDITOR_FOLLOW_APP`]
//! derives the editor colors from the active app scheme.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

use eframe::egui::Color32;

pub const DEFAULT_LIGHT: &str = "Crisp";
pub const DEFAULT_DARK: &str = "Modern";
pub const DEFAULT_EDITOR_LIGHT: &str = "IntelliJ Light";
pub const DEFAULT_EDITOR_DARK: &str = "Darcula";
/// Editor scheme name meaning "use the app scheme's colors".
pub const EDITOR_FOLLOW_APP: &str = "App";

const BUILTIN: [&str; 10] = [
    include_str!("../../assets/themes/crisp.css"),
    include_str!("../../assets/themes/muddy.css"),
    include_str!("../../assets/themes/modern.css"),
    include_str!("../../assets/themes/monokai.css"),
    include_str!("../../assets/themes/dracula.css"),
    include_str!("../../assets/themes/editor/intellij-light.css"),
    include_str!("../../assets/themes/editor/github-light.css"),
    include_str!("../../assets/themes/editor/darcula.css"),
    include_str!("../../assets/themes/editor/monokai.css"),
    include_str!("../../assets/themes/editor/dracula.css"),
];

#[derive(Debug, Clone)]
pub struct Scheme {
    pub name: String,
    pub dark: bool,
    /// Editor scheme (`/* @kind: editor */`) rather than an app scheme.
    pub editor: bool,
    /// Built into the app (false: loaded from the user's themes folder).
    pub builtin: bool,
    pub vars: HashMap<String, Color32>,
    /// `--ctrl-shadow: none` turns control and popup shadows off.
    pub shadow: bool,
}

impl Scheme {
    pub fn color(&self, key: &str) -> Color32 {
        self.vars.get(key).copied().unwrap_or(Color32::MAGENTA)
    }
}

/// Parses a scheme file. Lines that are not valid declarations are reported in `errors`.
pub fn parse(src: &str, fallback_name: &str, errors: &mut Vec<String>) -> Scheme {
    let mut name = fallback_name.to_string();
    let mut dark = false;
    let mut editor = false;
    let mut body = String::new();
    // Strip comments, reading `@key: value` metadata from them.
    let mut rest = src;
    while let Some(start) = rest.find("/*") {
        body.push_str(&rest[..start]);
        let end = rest[start..].find("*/").map(|e| start + e + 2).unwrap_or(rest.len());
        let comment = rest[start + 2..end.saturating_sub(2).max(start + 2)].trim();
        if let Some(v) = comment.strip_prefix("@name:") {
            name = v.trim().to_string();
        } else if let Some(v) = comment.strip_prefix("@mode:") {
            dark = v.trim().eq_ignore_ascii_case("dark");
        } else if let Some(v) = comment.strip_prefix("@kind:") {
            editor = v.trim().eq_ignore_ascii_case("editor");
        }
        rest = &rest[end..];
    }
    body.push_str(rest);

    let mut raw: Vec<(String, String)> = Vec::new();
    for decl in body.split([';', '{', '}']) {
        let decl = decl.trim();
        let Some(decl) = decl.strip_prefix("--") else {
            if !decl.is_empty() && !decl.starts_with(':') && !decl.starts_with('[') && !decl.starts_with('@') {
                errors.push(format!("{name}: ignored `{decl}`"));
            }
            continue;
        };
        match decl.split_once(':') {
            Some((k, v)) => raw.push((k.trim().to_string(), v.trim().to_string())),
            None => errors.push(format!("{name}: ignored `--{decl}`")),
        }
    }

    let lookup: HashMap<&str, &str> = raw.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut vars = HashMap::new();
    let mut shadow = true;
    for (k, v) in &raw {
        if k == "ctrl-shadow" {
            shadow = v != "none";
            continue;
        }
        match resolve(v, &lookup, 0) {
            Some(c) => {
                vars.insert(k.clone(), c);
            }
            None => errors.push(format!("{name}: invalid value for --{k}: `{v}`")),
        }
    }
    Scheme { name, dark, editor, builtin: false, vars, shadow }
}

fn resolve(v: &str, lookup: &HashMap<&str, &str>, depth: u8) -> Option<Color32> {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix("var(").and_then(|s| s.strip_suffix(')')) {
        if depth > 8 {
            return None;
        }
        let (key, fallback) = match inner.split_once(',') {
            Some((k, f)) => (k.trim(), Some(f.trim())),
            None => (inner.trim(), None),
        };
        let key = key.strip_prefix("--")?;
        return match lookup.get(key) {
            Some(val) => resolve(val, lookup, depth + 1),
            None => fallback.and_then(|f| resolve(f, lookup, depth + 1)),
        };
    }
    parse_color(v)
}

pub fn parse_color(v: &str) -> Option<Color32> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("transparent") {
        return Some(Color32::TRANSPARENT);
    }
    if let Some(hex) = v.strip_prefix('#') {
        let n = |s: &str| u8::from_str_radix(s, 16).ok();
        let d = |c: char| u8::from_str_radix(&c.to_string(), 16).ok().map(|x| x * 17);
        let ch: Vec<char> = hex.chars().collect();
        return match hex.len() {
            3 => Some(Color32::from_rgb(d(ch[0])?, d(ch[1])?, d(ch[2])?)),
            6 => Some(Color32::from_rgb(n(&hex[0..2])?, n(&hex[2..4])?, n(&hex[4..6])?)),
            8 => Some(Color32::from_rgba_unmultiplied(n(&hex[0..2])?, n(&hex[2..4])?, n(&hex[4..6])?, n(&hex[6..8])?)),
            _ => None,
        };
    }
    let args = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }
    let c = |s: &str| s.trim().parse::<f32>().ok().map(|x| x.clamp(0.0, 255.0).round() as u8);
    let a = match parts.get(3) {
        Some(s) if s.ends_with('%') => s.trim_end_matches('%').parse::<f32>().ok()? / 100.0,
        Some(s) => s.parse::<f32>().ok()?,
        None => 1.0,
    };
    Some(Color32::from_rgba_unmultiplied(c(parts[0])?, c(parts[1])?, c(parts[2])?, (a.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// `<config dir>/themes/` — where user schemes are imported to.
pub fn user_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "tailgit", "tailgit").map(|d| d.config_dir().join("themes"))
}

pub struct Registry {
    pub schemes: Vec<Scheme>,
    pub errors: Vec<String>,
}

impl Registry {
    /// App schemes of one mode.
    pub fn names(&self, dark: bool) -> impl Iterator<Item = &Scheme> {
        self.of_kind(dark, false)
    }

    /// Editor schemes of one mode.
    pub fn editor_names(&self, dark: bool) -> impl Iterator<Item = &Scheme> {
        self.of_kind(dark, true)
    }

    fn of_kind(&self, dark: bool, editor: bool) -> impl Iterator<Item = &Scheme> {
        self.schemes.iter().filter(move |s| s.dark == dark && s.editor == editor)
    }

    /// The named scheme of a kind merged over that kind's default for the mode (missing vars fall back).
    fn resolve_kind(&self, name: &str, dark: bool, editor: bool) -> Scheme {
        let base_name = match (editor, dark) {
            (false, false) => DEFAULT_LIGHT,
            (false, true) => DEFAULT_DARK,
            (true, false) => DEFAULT_EDITOR_LIGHT,
            (true, true) => DEFAULT_EDITOR_DARK,
        };
        let find = |n: &str| self.of_kind(dark, editor).find(|s| s.name == n);
        let base = self.of_kind(dark, editor).find(|s| s.builtin && s.name == base_name).cloned().expect("built-in default scheme");
        let Some(s) = find(name).or_else(|| find(base_name)) else { return base };
        let mut out = base;
        out.name = s.name.clone();
        out.shadow = s.shadow;
        out.vars.extend(s.vars.iter().map(|(k, v)| (k.clone(), *v)));
        out
    }

    /// The named app scheme merged over the mode's default (missing vars fall back).
    pub fn resolved(&self, name: &str, dark: bool) -> Scheme {
        self.resolve_kind(name, dark, false)
    }

    /// The named editor scheme merged over the mode's default editor scheme.
    /// [`EDITOR_FOLLOW_APP`] maps the colors of the app scheme `app` instead.
    pub fn resolved_editor(&self, name: &str, dark: bool, app: &Scheme) -> Scheme {
        if name != EDITOR_FOLLOW_APP {
            return self.resolve_kind(name, dark, true);
        }
        let mut out = self.resolve_kind(if dark { DEFAULT_EDITOR_DARK } else { DEFAULT_EDITOR_LIGHT }, dark, true);
        out.name = EDITOR_FOLLOW_APP.into();
        // Editor variable <- app variable; merge/conflict tints keep the editor default.
        const MAP: [(&str, &str); 17] = [
            ("editor-bg", "content-bg"),
            ("editor-text", "text-primary"),
            ("syntax-keyword", "purple"),
            ("syntax-string", "green"),
            ("syntax-number", "orange"),
            ("syntax-comment", "text-muted"),
            ("syntax-annotation", "yellow"),
            ("syntax-method", "blue"),
            ("syntax-field", "red"),
            ("editor-lineno", "text-muted"),
            ("editor-sep", "border"),
            ("editor-icon", "text-secondary"),
            ("editor-icon-dim", "text-muted"),
            ("editor-link", "accent"),
            ("editor-hover", "row-hover"),
            ("editor-fold", "elevated-bg"),
            ("editor-btn-border", "ctrl-border"),
        ];
        for (ed, from) in MAP {
            if let Some(c) = app.vars.get(from) {
                out.vars.insert(ed.into(), *c);
            }
        }
        out
    }
}

/// Built-ins plus every `*.css` in the user themes folder (a user scheme overrides a built-in of the same name and mode).
pub fn load_all() -> Registry {
    let mut errors = Vec::new();
    let mut schemes: Vec<Scheme> = BUILTIN
        .iter()
        .map(|src| Scheme { builtin: true, ..parse(src, "builtin", &mut errors) })
        .collect();
    if let Some(dir) = user_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")))
            .collect();
        files.sort();
        for p in files {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read_to_string(&p) {
                Ok(src) => {
                    let s = parse(&src, &stem, &mut errors);
                    schemes.retain(|o| !(o.name == s.name && o.dark == s.dark && o.editor == s.editor));
                    schemes.push(s);
                }
                Err(e) => errors.push(format!("{}: {e}", p.display())),
            }
        }
    }
    Registry { schemes, errors }
}

/// Copies a `.css` file into the user themes folder; returns the scheme's name.
pub fn import(src: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "theme".into());
    let mut errors = Vec::new();
    let scheme = parse(&text, &stem, &mut errors);
    if scheme.vars.is_empty() {
        return Err(format!("No `--variable: value;` declarations found in {}", src.display()));
    }
    let dir = user_dir().ok_or("No config directory")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{stem}.css")), text).map_err(|e| e.to_string())?;
    Ok(scheme.name)
}

impl Scheme {
    /// Serializes as a theme file `parse` reads back (sorted, resolved colors).
    pub fn to_css(&self) -> String {
        let mut keys: Vec<&String> = self.vars.keys().collect();
        keys.sort();
        let kind = if self.editor { "/* @kind: editor */\n" } else { "" };
        let mut out = format!("/* @name: {} */\n/* @mode: {} */\n{kind}:root {{\n", self.name, if self.dark { "dark" } else { "light" });
        for k in keys {
            let c = self.vars[k];
            let hex = if c.a() == 255 {
                format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
            } else {
                let [r, g, b, a] = c.to_srgba_unmultiplied();
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
            };
            out.push_str(&format!("  --{k}: {hex};\n"));
        }
        if !self.shadow {
            out.push_str("  --ctrl-shadow: none;\n");
        }
        out.push_str("}\n");
        out
    }
}

/// Writes the named scheme (merged over the mode's defaults) to `dest`.
pub fn export(name: &str, dark: bool, dest: &std::path::Path) -> Result<(), String> {
    std::fs::write(dest, registry().resolved(name, dark).to_css()).map_err(|e| e.to_string())
}

/// Writes the active editor scheme of one mode to `dest` (as an editor theme file).
pub fn export_editor(dark: bool, dest: &std::path::Path) -> Result<(), String> {
    let mut s = (*editor_scheme(dark)).clone();
    if s.name == EDITOR_FOLLOW_APP {
        s.name = format!("{} Editor", palette(dark).name);
    }
    std::fs::write(dest, s.to_css()).map_err(|e| e.to_string())
}

// ---- Active palette -------------------------------------------------------

struct Active {
    registry: Arc<Registry>,
    light: Arc<Scheme>,
    dark: Arc<Scheme>,
    editor_light: Arc<Scheme>,
    editor_dark: Arc<Scheme>,
}

fn active() -> &'static RwLock<Active> {
    static ACTIVE: OnceLock<RwLock<Active>> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let registry = load_all();
        let light = Arc::new(registry.resolved(DEFAULT_LIGHT, false));
        let dark = Arc::new(registry.resolved(DEFAULT_DARK, true));
        let editor_light = Arc::new(registry.resolved_editor(DEFAULT_EDITOR_LIGHT, false, &light));
        let editor_dark = Arc::new(registry.resolved_editor(DEFAULT_EDITOR_DARK, true, &dark));
        RwLock::new(Active { registry: Arc::new(registry), light, dark, editor_light, editor_dark })
    })
}

/// Currently selected scheme for the given appearance.
pub fn palette(dark: bool) -> Arc<Scheme> {
    let a = active().read().unwrap_or_else(|e| e.into_inner());
    if dark { a.dark.clone() } else { a.light.clone() }
}

/// Currently selected editor scheme for the given appearance.
pub fn editor_scheme(dark: bool) -> Arc<Scheme> {
    let a = active().read().unwrap_or_else(|e| e.into_inner());
    if dark { a.editor_dark.clone() } else { a.editor_light.clone() }
}

pub fn registry() -> Arc<Registry> {
    active().read().unwrap_or_else(|e| e.into_inner()).registry.clone()
}

/// Selects app and editor schemes by name; `reload` re-reads the themes folder first.
pub fn select(light: &str, dark: &str, editor_light: &str, editor_dark: &str, reload: bool) {
    let mut a = active().write().unwrap_or_else(|e| e.into_inner());
    if reload {
        a.registry = Arc::new(load_all());
    }
    a.light = Arc::new(a.registry.resolved(light, false));
    a.dark = Arc::new(a.registry.resolved(dark, true));
    a.editor_light = Arc::new(a.registry.resolved_editor(editor_light, false, &a.light));
    a.editor_dark = Arc::new(a.registry.resolved_editor(editor_dark, true, &a.dark));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#fff"), Some(Color32::WHITE));
        assert_eq!(parse_color("#007aff"), Some(Color32::from_rgb(0, 122, 255)));
        assert_eq!(parse_color("#00000080"), Some(Color32::from_rgba_unmultiplied(0, 0, 0, 128)));
        assert_eq!(parse_color("rgba(0, 0, 0, 0.5)"), Some(Color32::from_rgba_unmultiplied(0, 0, 0, 128)));
        assert_eq!(parse_color("rgb(1 2 3)"), Some(Color32::from_rgb(1, 2, 3)));
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn vars_comments_and_meta() {
        let mut errs = Vec::new();
        let s = parse("/* @name: X */ /* @mode: dark */ :root { --a: #111; /* c */ --b: var(--a); --c: var(--z, #222); --ctrl-shadow: none; }", "f", &mut errs);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(s.name, "X");
        assert!(s.dark && !s.shadow);
        assert_eq!(s.color("b"), Color32::from_gray(17));
        assert_eq!(s.color("c"), Color32::from_gray(34));
    }

    #[test]
    fn builtins_parse_clean_and_fallback() {
        let mut errs = Vec::new();
        for src in BUILTIN {
            parse(src, "b", &mut errs);
        }
        assert!(errs.is_empty(), "{errs:?}");
        let reg = Registry {
            schemes: BUILTIN.iter().map(|s| Scheme { builtin: true, ..parse(s, "b", &mut errs) }).collect(),
            errors: vec![],
        };
        let base = reg.resolved(DEFAULT_LIGHT, false);
        let muddy = reg.resolved("Muddy", false);
        assert_eq!(muddy.vars.len(), base.vars.len());
        assert_eq!(muddy.color("accent"), base.color("accent"));
        assert!(!muddy.shadow);
        assert_eq!(reg.resolved("Unknown", true).name, DEFAULT_DARK);
        assert_eq!(reg.names(true).count(), 3);

        // Editor schemes: listed apart from app schemes, same-name schemes do not clash.
        assert_eq!(reg.editor_names(false).count(), 2);
        assert_eq!(reg.editor_names(true).count(), 3);
        assert!(!reg.resolved("Monokai", true).vars.contains_key("syntax-keyword"));
        let darcula = reg.resolved_editor(DEFAULT_EDITOR_DARK, true, &base);
        assert_eq!(darcula.color("editor-bg"), Color32::from_rgb(30, 31, 34));
        let monokai = reg.resolved_editor("Monokai", true, &base);
        assert_eq!(monokai.vars.len(), darcula.vars.len(), "missing editor vars fall back to Darcula");
        assert_eq!(reg.resolved_editor("Unknown", false, &base).name, DEFAULT_EDITOR_LIGHT);
        let app_dark = reg.resolved("Monokai", true);
        let follow = reg.resolved_editor(EDITOR_FOLLOW_APP, true, &app_dark);
        assert_eq!(follow.color("editor-bg"), app_dark.color("content-bg"));
        assert_eq!(follow.color("merge-conflict-fill"), darcula.color("merge-conflict-fill"));
    }
}
