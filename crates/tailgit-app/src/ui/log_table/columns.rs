//! Column layout, order, widths and visibility (persisted in egui memory).

use eframe::egui;

use super::MIN_SUBJECT_W;
use crate::settings::{LabelPrefs, LogColumns, LOG_COLS};

/// User-resizable widths of the columns right of the subject.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ColWidths {
    pub branches: f32,
    pub author: f32,
    pub hash: f32,
    pub date: f32,
    pub tags: f32,
}

impl ColWidths {
    pub fn meta(&self) -> f32 {
        self.author + self.hash + self.date
    }

    /// Width of the Branches and Tags columns that are shown.
    pub fn refs(&self, branches: bool, tags: bool) -> f32 {
        (if branches { self.branches } else { 0.0 }) + if tags { self.tags } else { 0.0 }
    }
}

/// Which of Author / Hash / Date are shown (persisted in egui memory).
pub(super) fn col_visibility(ctx: &egui::Context) -> [bool; 3] {
    log_columns(ctx).visible
}

/// Current column state (seeded from Settings at startup, saved back by the app).
pub fn log_columns(ctx: &egui::Context) -> LogColumns {
    ctx.data(|d| d.get_temp::<LogColumns>(egui::Id::NULL)).unwrap_or_default()
}

pub fn set_log_columns(ctx: &egui::Context, c: LogColumns) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, c));
}

/// Branch / tag label placement and look, published from Settings into egui temp data.
pub(super) fn label_prefs(ctx: &egui::Context) -> LabelPrefs {
    ctx.data(|d| d.get_temp(egui::Id::NULL.with(crate::ui::settings_window::LABEL_PREFS))).unwrap_or_default()
}

/// Column ids: 0 Subject (flexible), 1 Branches, 2 Author, 3 Hash, 4 Date, 5 Tags.
pub(super) const COL_NAMES: [&str; LOG_COLS] = ["Subject", "Branches", "Author", "Hash", "Date", "Tags"];

/// Header title of a column: the Branches column reads "Refs" when tags share it.
pub(super) fn col_name(k: usize, prefs: &LabelPrefs) -> &'static str {
    if k == 1 && prefs.shares_column() { "Refs" } else { COL_NAMES[k] }
}

/// Left-to-right order of all columns (persisted).
pub(super) fn col_order(ctx: &egui::Context) -> [usize; LOG_COLS] {
    log_columns(ctx).order
}

/// Left edge (relative to the row's left) and width of every column; Subject takes what is left.
pub(super) fn col_layout(order: [usize; LOG_COLS], fixed: [f32; LOG_COLS], total: f32) -> ([f32; LOG_COLS], [f32; LOG_COLS]) {
    let mut w = fixed;
    w[0] = (total - fixed.iter().sum::<f32>()).max(MIN_SUBJECT_W.min(total));
    let mut left = [0.0; LOG_COLS];
    let mut x = 0.0;
    for &k in &order {
        left[k] = x;
        x += w[k];
    }
    (left, w)
}
