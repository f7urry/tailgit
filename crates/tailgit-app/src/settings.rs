//! Persisted preferences: recent repositories and favorite branches.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub recent: Vec<String>,
    /// Maximum number of recent folders kept and shown.
    #[serde(default = "default_recent_limit")]
    pub recent_limit: usize,
    /// Repository root -> favorite ref names (e.g. `main`, `origin/main`).
    #[serde(default)]
    pub favorites: BTreeMap<String, BTreeSet<String>>,
    /// Workspace root -> log filters chosen in the Filters popover.
    #[serde(default)]
    pub log_filters: BTreeMap<String, SavedFilters>,
    #[serde(default)]
    pub side_by_side: bool,
    /// Merge window: "Automatically apply non-conflicting changes" (off by default, as in IntelliJ).
    #[serde(default)]
    pub merge_auto_apply: bool,
    /// Pull strategies offered in the Pull menus (at least one; a single one is the default).
    #[serde(default = "yes")]
    pub pull_merge: bool,
    #[serde(default = "yes")]
    pub pull_rebase: bool,
    #[serde(default = "yes")]
    pub pull_ff: bool,
    /// Log every git command (with its output) to the Output panel.
    #[serde(default)]
    pub verbose_git: bool,
    /// Conflicts dialog: "Group by directory".
    #[serde(default)]
    pub conflicts_group_by_dir: bool,
    #[serde(default)]
    pub appearance: Appearance,
    /// Color scheme used in light appearance (a CSS theme name, see `theme::css`).
    #[serde(default = "default_light_scheme")]
    pub light_scheme: String,
    /// Color scheme used in dark appearance.
    #[serde(default = "default_dark_scheme")]
    pub dark_scheme: String,
    /// Editor (diff panel, merge window, file editor) scheme in light appearance; "App" follows `light_scheme`.
    #[serde(default = "default_editor_light_scheme")]
    pub editor_light_scheme: String,
    /// Editor scheme in dark appearance; "App" follows `dark_scheme`.
    #[serde(default = "default_editor_dark_scheme")]
    pub editor_dark_scheme: String,
    /// Interface font family: "Inter" (bundled), "System" (SF Pro) or any installed family.
    #[serde(default = "default_ui_font")]
    pub ui_font: String,
    /// Font hinting: snaps glyphs to the pixel grid for crisper text.
    #[serde(default = "yes")]
    pub text_hinting: bool,
    /// Sub-pixel glyph positioning (smoother spacing, slightly blurrier).
    #[serde(default)]
    pub text_subpixel: bool,
    /// Weight of the interface font (variable `wght` axis, 300-700).
    #[serde(default = "default_ui_font_weight")]
    pub ui_font_weight: f32,
    /// Interface (body) font size in points.
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: f32,
    /// Largest file the file editor opens, in MB.
    #[serde(default = "default_max_open_mb")]
    pub max_open_mb: u32,
    /// Color code by syntax; off shows it in the plain text color.
    #[serde(default = "yes")]
    pub editor_syntax: bool,
    /// Code font of the diff view, merge window and file editor: "System" (SF Mono) or an installed family.
    #[serde(default = "default_editor_font")]
    pub editor_font: String,
    /// Code font size in points (diff view, merge window, file editor).
    #[serde(default = "default_diff_font_size")]
    pub diff_font_size: f32,
    /// Diff view: show the `-` / `+` marks in the gutter.
    #[serde(default = "yes")]
    pub diff_marks: bool,
    /// Sort commits topologically instead of by date.
    #[serde(default)]
    pub sort_topo: bool,
    /// Where branch labels are drawn in the commit log.
    #[serde(default)]
    pub label_position: LabelPosition,
    /// How branch labels look.
    #[serde(default)]
    pub label_style: LabelStyle,
    /// Where tag labels are drawn in the commit log.
    #[serde(default)]
    pub tag_position: LabelPosition,
    /// How tag labels look.
    #[serde(default)]
    pub tag_style: TagStyle,
    /// When branches and tags both use a column: one column each, or a shared "Refs" column.
    #[serde(default)]
    pub ref_columns: RefColumns,
    /// Clicking a branch in the sidebar opens its history in a split panel
    /// next to the current checkout (instead of filtering the log).
    #[serde(default)]
    pub branch_click_split: bool,
    /// How the branch split panel is arranged.
    #[serde(default)]
    pub split_orientation: SplitOrientation,
    /// Commit log column order, widths and visibility.
    #[serde(default)]
    pub log_columns: LogColumns,
    /// Branch sidebar visibility (status bar toggle).
    #[serde(default = "yes")]
    pub show_sidebar: bool,
    /// Details pane visibility (status bar toggle).
    #[serde(default = "yes")]
    pub show_details: bool,
    /// Sidebar Stashes section collapsed.
    #[serde(default)]
    pub stashes_collapsed: bool,
    /// Commit tab: "Commit" (message) panel collapsed.
    #[serde(default)]
    pub commit_msg_collapsed: bool,
    /// Commit tab: "Changes" (files) panel collapsed.
    #[serde(default)]
    pub commit_files_collapsed: bool,
    /// Commit tab: show changed files as a directory tree instead of a flat list.
    #[serde(default)]
    pub commit_files_tree: bool,
    /// Go to file (Cmd+P) palette size, kept after the user resizes it.
    #[serde(default = "default_quick_open_size")]
    pub quick_open_size: [f32; 2],
}

/// Log filters remembered per workspace.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedFilters {
    pub user: String,
    pub after: String,
    pub before: String,
    pub paths: String,
    pub no_merges: bool,
}

/// Number of commit log columns.
pub const LOG_COLS: usize = 6;

/// Commit log columns: ids are 0 Subject, 1 Branches, 2 Author, 3 Hash, 4 Date, 5 Tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "LogColumnsRaw")]
pub struct LogColumns {
    /// Left-to-right order of all columns.
    pub order: [usize; LOG_COLS],
    /// Widths of Branches, Author, Hash, Date and Tags.
    pub widths: [f32; LOG_COLS - 1],
    /// Whether Author, Hash and Date are shown.
    pub visible: [bool; 3],
}

const DEFAULT_COL_WIDTHS: [f32; LOG_COLS - 1] = [230.0, 180.0, 84.0, 170.0, 150.0];

impl Default for LogColumns {
    fn default() -> Self {
        LogColumns { order: [0, 1, 2, 3, 4, 5], widths: DEFAULT_COL_WIDTHS, visible: [true; 3] }
    }
}

/// Saved form of [`LogColumns`]; older settings have fewer columns, so lengths may vary.
#[derive(Deserialize, Default)]
#[serde(default)]
struct LogColumnsRaw {
    order: Vec<usize>,
    widths: Vec<f32>,
    visible: Option<[bool; 3]>,
}

impl From<LogColumnsRaw> for LogColumns {
    fn from(raw: LogColumnsRaw) -> Self {
        // Keep valid ids in their saved order, then append the missing ones.
        let mut seen = [false; LOG_COLS];
        let mut order: Vec<usize> =
            raw.order.into_iter().filter(|&k| k < LOG_COLS && !std::mem::replace(&mut seen[k], true)).collect();
        order.extend((0..LOG_COLS).filter(|&k| !seen[k]));
        let mut widths = DEFAULT_COL_WIDTHS;
        for (w, saved) in widths.iter_mut().zip(raw.widths) {
            *w = saved;
        }
        LogColumns {
            order: order.try_into().unwrap_or([0, 1, 2, 3, 4, 5]),
            widths,
            visible: raw.visible.unwrap_or([true; 3]),
        }
    }
}

impl LogColumns {
    /// Falls back to defaults for anything that is not a valid saved layout.
    pub fn sanitized(mut self) -> Self {
        let mut seen = [false; LOG_COLS];
        let ok = self.order.iter().all(|&k| k < LOG_COLS && !std::mem::replace(&mut seen[k], true));
        if !ok {
            self.order = [0, 1, 2, 3, 4, 5];
        }
        for w in &mut self.widths {
            *w = if w.is_finite() { w.clamp(48.0, 800.0) } else { 150.0 };
        }
        self
    }
}

fn default_ui_font() -> String { "Inter".into() }
fn default_light_scheme() -> String { crate::theme::css::DEFAULT_LIGHT.into() }
fn default_dark_scheme() -> String { crate::theme::css::DEFAULT_DARK.into() }
fn default_editor_light_scheme() -> String { crate::theme::css::DEFAULT_EDITOR_LIGHT.into() }
fn default_editor_dark_scheme() -> String { crate::theme::css::DEFAULT_EDITOR_DARK.into() }
fn default_ui_font_weight() -> f32 { 450.0 }
fn default_ui_font_size() -> f32 { 13.0 }
fn default_diff_font_size() -> f32 { 12.5 }

fn default_editor_font() -> String { "System".into() }
fn default_recent_limit() -> usize { 10 }
fn yes() -> bool { true }

fn default_max_open_mb() -> u32 { 1 }
fn default_quick_open_size() -> [f32; 2] { [640.0, 520.0] }

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelPosition {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
    Column,
    Hidden,
}

impl LabelPosition {
    pub const ALL: [(LabelPosition, &'static str); 6] = [
        (LabelPosition::Top, "On top of subject"),
        (LabelPosition::Bottom, "On bottom of subject"),
        (LabelPosition::Left, "On the left of subject"),
        (LabelPosition::Right, "On the right of subject"),
        (LabelPosition::Column, "Separate column"),
        (LabelPosition::Hidden, "Not visible"),
    ];
}

/// Branch split panel arrangement (IntelliJ naming: "vertical" = side by side).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitOrientation {
    /// Side by side, separated by a vertical divider.
    #[default]
    Vertical,
    /// Stacked top / bottom, separated by a horizontal divider.
    Horizontal,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelStyle {
    #[default]
    Colorful,
    Accent,
    Border,
}

impl LabelStyle {
    pub const ALL: [(LabelStyle, &'static str); 3] = [
        (LabelStyle::Colorful, "Colorful"),
        (LabelStyle::Accent, "Accent color"),
        (LabelStyle::Border, "Only border, no background"),
    ];
}

/// Look of tag labels: the branch pill styles plus a compact icon.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TagStyle {
    #[default]
    Colorful,
    Accent,
    Border,
    /// One tag icon per commit; the names show on hover.
    Icon,
}

impl TagStyle {
    pub const ALL: [(TagStyle, &'static str); 4] = [
        (TagStyle::Colorful, "Colorful"),
        (TagStyle::Accent, "Accent color"),
        (TagStyle::Border, "Only border, no background"),
        (TagStyle::Icon, "Icon only (name on hover)"),
    ];
}

/// Where branch and tag labels go when both are in a separate column.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefColumns {
    /// A "Branches" column and a "Tags" column.
    #[default]
    Separate,
    /// One "Refs" column with branches, then tags.
    Shared,
}

/// Branch and tag label preferences, as the commit log reads them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LabelPrefs {
    pub branch_pos: LabelPosition,
    pub branch_style: LabelStyle,
    pub tag_pos: LabelPosition,
    pub tag_style: TagStyle,
    pub ref_columns: RefColumns,
}

impl LabelPrefs {
    pub fn of(s: &Settings) -> Self {
        LabelPrefs {
            branch_pos: s.label_position,
            branch_style: s.label_style,
            tag_pos: s.tag_position,
            tag_style: s.tag_style,
            ref_columns: s.ref_columns,
        }
    }

    /// Log column id that holds the branch pills, if any.
    pub fn branch_col(&self) -> Option<usize> {
        (self.branch_pos == LabelPosition::Column).then_some(1)
    }

    /// Log column id that holds the tag pills: the Branches column when shared, else the Tags column.
    pub fn tag_col(&self) -> Option<usize> {
        (self.tag_pos == LabelPosition::Column).then(|| if self.shares_column() { 1 } else { 5 })
    }

    /// Branches and tags are drawn together in one "Refs" column.
    pub fn shares_column(&self) -> bool {
        self.ref_columns == RefColumns::Shared && self.branch_pos == LabelPosition::Column && self.tag_pos == LabelPosition::Column
    }
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_str("{}").expect("all fields have serde defaults")
    }
}

fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "tailgit", "tailgit").map(|d| d.config_dir().join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }

    /// Enabled pull strategies with their menu labels; never empty, the first is the default.
    pub fn pull_modes(&self) -> Vec<(&'static str, git_core::ops::PullMode)> {
        use git_core::ops::PullMode;
        let all = [
            (self.pull_merge, "Merge", PullMode::Merge),
            (self.pull_rebase, "Rebase", PullMode::Rebase),
            (self.pull_ff, "Fast-Forward", PullMode::FastForwardOnly),
        ];
        let v: Vec<_> = all.iter().filter(|a| a.0).map(|a| (a.1, a.2)).collect();
        if v.is_empty() { vec![("Merge", PullMode::Merge)] } else { v }
    }

    pub fn add_recent(&mut self, root: &str) {
        self.recent.retain(|r| r != root);
        self.recent.insert(0, root.to_string());
        self.recent.truncate(self.recent_limit.clamp(1, 30));
        self.save();
    }

    /// Applies a changed `recent_limit` to the stored list.
    pub fn trim_recent(&mut self) {
        self.recent_limit = self.recent_limit.clamp(1, 30);
        self.recent.truncate(self.recent_limit);
    }

    pub fn remove_recent(&mut self, root: &str) {
        self.recent.retain(|r| r != root);
        self.save();
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.save();
    }

    /// Stores (or clears, when empty) the filters of one workspace and saves.
    pub fn set_log_filters(&mut self, root: &str, f: SavedFilters) {
        if f == SavedFilters::default() {
            self.log_filters.remove(root);
        } else {
            self.log_filters.insert(root.to_string(), f);
        }
        self.save();
    }

    pub fn is_favorite(&self, root: &str, name: &str) -> bool {
        self.favorites.get(root).is_some_and(|s| s.contains(name))
    }

    pub fn toggle_favorite(&mut self, root: &str, name: &str) {
        let set = self.favorites.entry(root.to_string()).or_default();
        if !set.remove(name) {
            set.insert(name.to_string());
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_five_column_layout_loads_and_gains_tags_column() {
        let s: Settings = serde_json::from_str(
            r#"{"sort_topo": true, "log_columns": {"order": [2, 0, 1, 3, 4], "widths": [200.0, 100.0, 90.0, 160.0], "visible": [true, false, true]}}"#,
        )
        .unwrap();
        assert!(s.sort_topo, "other settings survive");
        assert_eq!(s.log_columns.order, [2, 0, 1, 3, 4, 5]);
        assert_eq!(s.log_columns.widths, [200.0, 100.0, 90.0, 160.0, 150.0]);
        assert_eq!(s.log_columns.visible, [true, false, true]);
        assert_eq!(s.tag_position, LabelPosition::Bottom);
        assert_eq!(s.tag_style, TagStyle::Colorful);
        assert!(!s.verbose_git);
        assert_eq!((s.editor_light_scheme.as_str(), s.editor_dark_scheme.as_str()), ("IntelliJ Light", "Darcula"));
    }

    #[test]
    fn tags_share_column_only_when_both_in_columns() {
        let mut p = LabelPrefs { tag_pos: LabelPosition::Column, ref_columns: RefColumns::Shared, ..Default::default() };
        assert_eq!(p.tag_col(), Some(5));
        p.branch_pos = LabelPosition::Column;
        assert_eq!((p.branch_col(), p.tag_col()), (Some(1), Some(1)));
        p.ref_columns = RefColumns::Separate;
        assert_eq!(p.tag_col(), Some(5));
    }
}
