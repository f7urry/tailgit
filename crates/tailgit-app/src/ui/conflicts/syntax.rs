//! Small token-based highlighter for the merge window and file editor (colours from the editor scheme).
//!
//! It is deliberately simple (no multi-line state): keywords, strings, numbers, comments,
//! annotations, method names, constants and field declarations are enough to read a diff.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    text::{LayoutJob, TextFormat},
    Color32, FontId,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Java,
    Js,
    Rust,
    Python,
    Plain,
}

impl Lang {
    pub fn from_path(path: &str) -> Lang {
        let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "java" | "kt" | "kts" | "scala" | "groovy" | "gradle" | "cs" | "c" | "h" | "cpp" | "hpp" | "cc" | "go"
            | "swift" | "dart" => Lang::Java,
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => Lang::Js,
            "rs" => Lang::Rust,
            "py" => Lang::Python,
            _ => Lang::Plain,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Keyword,
    Str,
    Number,
    Comment,
    Annotation,
    Method,
    Field,
}

/// Every colour the merge window uses.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub text: Color32,
    pub keyword: Color32,
    pub string: Color32,
    pub number: Color32,
    pub comment: Color32,
    pub annotation: Color32,
    pub method: Color32,
    pub field: Color32,
    pub lineno: Color32,
    pub sep: Color32,
    pub icon: Color32,
    pub icon_dim: Color32,
    pub link: Color32,
    pub hover: Color32,
    pub fold: Color32,
    pub btn_border: Color32,
    pub primary: Color32,
    pub side_fill: Color32,
    pub side_border: Color32,
    pub result_fill: Color32,
    pub applied_fill: Color32,
    pub applied_border: Color32,
    pub conflict_side_fill: Color32,
    pub conflict_border: Color32,
    pub conflict_fill: Color32,
    pub conflict_mark: Color32,
    pub thumb: Color32,
    /// Color code by syntax; otherwise everything uses `text`.
    pub highlight: bool,
}

static HIGHLIGHT: AtomicBool = AtomicBool::new(true);

/// Turns syntax colors on or off for every palette read from now on.
pub fn set_highlight(on: bool) {
    HIGHLIGHT.store(on, Ordering::Relaxed);
}

/// Colours of the active editor scheme (see `theme::css`, `/* @kind: editor */`).
pub fn palette(dark: bool) -> Palette {
    Palette::from_scheme(&crate::theme::css::editor_scheme(dark))
}

impl Palette {
    /// Reads every field from a resolved editor scheme's `--editor-*`, `--syntax-*` and `--merge-*` variables.
    pub fn from_scheme(s: &crate::theme::css::Scheme) -> Palette {
        let v = |k: &str| s.color(k);
        Palette {
            bg: v("editor-bg"),
            text: v("editor-text"),
            keyword: v("syntax-keyword"),
            string: v("syntax-string"),
            number: v("syntax-number"),
            comment: v("syntax-comment"),
            annotation: v("syntax-annotation"),
            method: v("syntax-method"),
            field: v("syntax-field"),
            lineno: v("editor-lineno"),
            sep: v("editor-sep"),
            icon: v("editor-icon"),
            icon_dim: v("editor-icon-dim"),
            link: v("editor-link"),
            hover: v("editor-hover"),
            fold: v("editor-fold"),
            btn_border: v("editor-btn-border"),
            primary: v("editor-primary"),
            side_fill: v("merge-side-fill"),
            side_border: v("merge-side-border"),
            result_fill: v("merge-result-fill"),
            applied_fill: v("merge-applied-fill"),
            applied_border: v("merge-applied-border"),
            conflict_side_fill: v("merge-conflict-side-fill"),
            conflict_border: v("merge-conflict-border"),
            conflict_fill: v("merge-conflict-fill"),
            conflict_mark: v("merge-conflict-mark"),
            thumb: v("editor-thumb"),
            highlight: HIGHLIGHT.load(Ordering::Relaxed),
        }
    }

    fn color(&self, k: Kind) -> Color32 {
        match k {
            Kind::Plain => self.text,
            Kind::Keyword => self.keyword,
            Kind::Str => self.string,
            Kind::Number => self.number,
            Kind::Comment => self.comment,
            Kind::Annotation => self.annotation,
            Kind::Method => self.method,
            Kind::Field => self.field,
        }
    }
}

const JAVA_KW: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default",
    "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements",
    "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public",
    "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws",
    "transient", "try", "void", "volatile", "while", "var", "record", "true", "false", "null", "fun", "val",
    "object", "when", "is", "in", "override", "data", "sealed", "interface", "namespace", "using", "func", "defer",
];
const JS_KW: &[&str] = &[
    "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do",
    "else", "enum", "export", "extends", "false", "finally", "for", "from", "function", "if", "implements", "import",
    "in", "instanceof", "interface", "let", "new", "null", "of", "private", "protected", "public", "readonly",
    "return", "static", "super", "switch", "this", "throw", "true", "try", "type", "typeof", "undefined", "var",
    "void", "while", "with", "yield",
];
const RUST_KW: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self",
    "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while",
];
const PY_KW: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except",
    "False", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "None", "nonlocal", "not",
    "or", "pass", "raise", "return", "True", "try", "while", "with", "yield",
];

fn keywords(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Java => JAVA_KW,
        Lang::Js => JS_KW,
        Lang::Rust => RUST_KW,
        Lang::Python => PY_KW,
        Lang::Plain => &[],
    }
}

/// Byte range of the field name when the line is a Java-style field declaration.
fn field_decl(line: &str, lang: Lang) -> Option<(usize, usize)> {
    if lang != Lang::Java {
        return None;
    }
    let t = line.trim_start();
    let base = line.len() - t.len();
    const MODS: [&str; 6] = ["private ", "protected ", "public ", "static ", "final ", "volatile "];
    if !MODS.iter().any(|m| t.starts_with(m)) || !t.trim_end().ends_with(';') {
        return None;
    }
    let head = t.split(['=', ';']).next().unwrap_or("");
    if head.contains('(') {
        return None;
    }
    let head = head.trim_end();
    let start = head.rfind(char::is_whitespace).map(|p| p + 1).unwrap_or(0);
    (start < head.len()).then_some((base + start, base + head.len()))
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}
fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// Contiguous `(start, end, kind)` byte ranges covering `line` (no trailing newline).
pub fn tokenize(line: &str, lang: Lang) -> Vec<(usize, usize, Kind)> {
    let n = line.len();
    if lang == Lang::Plain || n == 0 {
        return vec![(0, n, Kind::Plain)];
    }
    let b = line.as_bytes();
    let trimmed = line.trim_start();
    let whole_comment = if lang == Lang::Python {
        trimmed.starts_with('#')
    } else {
        trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("* ") || trimmed == "*" || trimmed.starts_with("*/")
    };
    if whole_comment {
        return vec![(0, n, Kind::Comment)];
    }
    let kw = keywords(lang);
    let field = field_decl(line, lang);
    let mut out: Vec<(usize, usize, Kind)> = Vec::new();
    let mut push = |s: usize, e: usize, k: Kind| {
        if let Some(last) = out.last_mut() {
            if last.2 == k && last.1 == s {
                last.1 = e;
                return;
            }
        }
        out.push((s, e, k));
    };
    let mut i = 0;
    while i < n {
        let ch = b[i];
        if ch.is_ascii_whitespace() {
            let mut j = i;
            while j < n && b[j].is_ascii_whitespace() {
                j += 1;
            }
            push(i, j, Kind::Plain);
            i = j;
        } else if (lang == Lang::Python && ch == b'#') || (lang != Lang::Python && line[i..].starts_with("//")) {
            push(i, n, Kind::Comment);
            i = n;
        } else if lang != Lang::Python && line[i..].starts_with("/*") {
            let end = line[i + 2..].find("*/").map(|p| i + 2 + p + 2).unwrap_or(n);
            push(i, end, Kind::Comment);
            i = end;
        } else if ch == b'"' || (ch == b'\'' && lang != Lang::Rust) || (ch == b'`' && lang == Lang::Js) {
            let q = ch;
            let mut j = i + 1;
            while j < n {
                if b[j] == b'\\' {
                    j += 2;
                } else if b[j] == q {
                    j += 1;
                    break;
                } else {
                    j += 1;
                }
            }
            let j = j.min(n);
            // Never split a multi-byte character.
            let j = (j..=n).find(|&k| line.is_char_boundary(k)).unwrap_or(n);
            push(i, j, Kind::Str);
            i = j;
        } else if ch == b'@' && matches!(lang, Lang::Java | Lang::Js) && i + 1 < n && is_ident_start(b[i + 1]) {
            let mut j = i + 1;
            while j < n && (is_ident(b[j]) || b[j] == b'.') {
                j += 1;
            }
            push(i, j, Kind::Annotation);
            i = j;
        } else if ch.is_ascii_digit() {
            let mut j = i;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || (b[j] == b'.' && j + 1 < n && b[j + 1].is_ascii_digit())) {
                j += 1;
            }
            push(i, j, Kind::Number);
            i = j;
        } else if is_ident_start(ch) {
            let mut j = i;
            while j < n && is_ident(b[j]) {
                j += 1;
            }
            let word = &line[i..j];
            let next = line[j..].trim_start().bytes().next();
            let kind = if kw.contains(&word) {
                Kind::Keyword
            } else if next == Some(b'(') && ch.is_ascii_lowercase() {
                Kind::Method
            } else if word.len() > 1 && word.bytes().all(|x| x.is_ascii_uppercase() || x.is_ascii_digit() || x == b'_') {
                Kind::Field
            } else if field == Some((i, j)) {
                Kind::Field
            } else {
                Kind::Plain
            };
            push(i, j, kind);
            i = j;
        } else {
            let len = line[i..].chars().next().map_or(1, char::len_utf8);
            push(i, i + len, Kind::Plain);
            i += len;
        }
    }
    out
}

/// A layout job for `text` (any number of lines) with every row `line_height` tall and no wrapping.
pub fn job(text: &str, lang: Lang, pal: &Palette, font: &FontId, line_height: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let tokens = |line: &str| match (pal.highlight, line.is_empty()) {
        (true, _) => tokenize(line, lang),
        (false, true) => Vec::new(),
        (false, false) => vec![(0, line.len(), Kind::Plain)],
    };
    let fmt = |k: Kind| TextFormat {
        font_id: font.clone(),
        color: pal.color(k),
        italics: k == Kind::Comment,
        line_height: Some(line_height),
        ..Default::default()
    };
    for raw in text.split_inclusive('\n') {
        let (body, nl) = match raw.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (raw, ""),
        };
        for (s, e, k) in tokens(body) {
            job.append(&body[s..e], 0.0, fmt(k));
        }
        if !nl.is_empty() {
            job.append(nl, 0.0, fmt(Kind::Plain));
        }
    }
    if job.sections.is_empty() {
        job.append("", 0.0, fmt(Kind::Plain));
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_off_uses_only_the_text_color() {
        let code = "public class A {\n\n    // note\n}";
        let mut pal = palette(false);
        let colors = |pal: &Palette| {
            let job = job(code, Lang::Java, pal, &FontId::monospace(12.0), 18.0);
            assert_eq!(job.text, code);
            job.sections.iter().map(|s| (s.format.color, s.format.italics)).collect::<Vec<_>>()
        };
        pal.highlight = true;
        assert!(colors(&pal).iter().any(|(c, _)| *c == pal.keyword));
        pal.highlight = false;
        assert!(colors(&pal).iter().all(|(c, italics)| *c == pal.text && !italics));
    }
}
