//! File pickers and helpers for creating / applying patches and bundles.

use std::path::{Path, PathBuf};

use crate::ops::Op;
use crate::ui::dialogs::Dialog;

/// A file-name-safe slug of a commit subject.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 48 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

pub fn save_patch(default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Patch", &["patch", "diff"]).set_file_name(default_name).save_file()
}

pub fn save_bundle(default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Git bundle", &["bundle"]).set_file_name(default_name).save_file()
}

pub fn pick_patch() -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Patch", &["patch", "diff", "mbox", "eml"]).add_filter("All files", &["*"]).pick_file()
}

pub fn pick_bundle() -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Git bundle", &["bundle"]).add_filter("All files", &["*"]).pick_file()
}

/// Asks for a patch file, then for confirmation.
pub fn apply_patch_dialog() -> Option<Dialog> {
    let file = pick_patch()?;
    let what = if git_core::ops::is_mbox_patch(&file) {
        "Its commits will be applied on top of the current branch (git am)."
    } else {
        "Its changes will be applied to the working tree (git apply)."
    };
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some(Dialog::Confirm {
        title: "Apply Patch".into(),
        text: format!("Apply {name}?\n\n{what}"),
        op: Op::ApplyPatch(file),
        danger: false,
        ok: "Apply".into(),
    })
}

/// Asks for a bundle file, verifies it and opens the branch picker.
pub fn apply_bundle_dialog(git: &git_core::Git) -> Result<Option<Dialog>, String> {
    let Some(file) = pick_bundle() else { return Ok(None) };
    bundle_dialog_for(git, &file).map(Some)
}

pub fn bundle_dialog_for(git: &git_core::Git, file: &Path) -> Result<Dialog, String> {
    let heads = git_core::ops::bundle_heads(git, file).map_err(|e| e.output())?;
    let heads: Vec<String> = heads.into_iter().map(|(_, r)| r).filter(|r| r != "HEAD").collect();
    if heads.is_empty() {
        return Err("The bundle has no branches to apply".into());
    }
    let branch = branch_from_ref(&heads[0]);
    Ok(Dialog::ApplyBundle { file: file.to_path_buf(), heads, selected: 0, branch })
}

pub fn branch_from_ref(r: &str) -> String {
    r.rsplit('/').next().unwrap_or(r).to_string()
}
