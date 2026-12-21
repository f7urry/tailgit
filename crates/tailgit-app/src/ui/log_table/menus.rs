//! Context menus for one or several selected commits.

use eframe::egui;
use git_core::ops::ResetMode;
use git_core::repo_state::RepoState;

use super::RowAction;
use crate::ops::Op;
use crate::ui::dialogs::{self, Dialog};

pub(super) fn row_menu(
    ui: &mut egui::Ui,
    c: &git_core::log::Commit,
    is_head: bool,
    current: Option<&str>,
    checkout_first: Option<&str>,
    repo_state: RepoState,
    actions: &mut Vec<RowAction>,
) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let on_branch = |a: RowAction| bind(checkout_first, a);
    let short = c.short_hash().to_string();
    let mut pending: Vec<RowAction> = Vec::new();
    let mut act = |ui: &mut egui::Ui, label: &str, a: RowAction| {
        if ui.button(label).clicked() {
            actions.push(a);
            ui.close();
        }
    };
    act(ui, "Copy Revision Number", RowAction::Copy(c.hash.clone()));
    act(ui, "Copy Subject", RowAction::Copy(c.subject.clone()));
    ui.separator();
    act(
        ui,
        "Checkout Revision",
        RowAction::Dialog(
            dialogs::confirm(
                "Checkout Revision",
                format!("Check out {short} in detached HEAD state?"),
                Op::CheckoutDetached(c.hash.clone()),
                false,
            )
            .expect("dialog"),
        ),
    );
    act(
        ui,
        "New Branch…",
        RowAction::Dialog(Dialog::NewBranch {
            start: c.hash.clone(),
            start_label: format!("{short} {}", c.subject),
            name: String::new(),
            checkout: true,
        }),
    );
    act(
        ui,
        "New Tag…",
        RowAction::Dialog(Dialog::NewTag {
            target: c.hash.clone(),
            target_label: format!("{short} {}", c.subject),
            name: String::new(),
            message: String::new(),
        }),
    );
    ui.separator();
    // Cherry-pick always applies to the checked-out branch, never the browsed one.
    act(ui, "Cherry-Pick", RowAction::Op(Op::CherryPick(vec![c.hash.clone()])));
    act(
        ui,
        "Revert Commit",
        on_branch(RowAction::Dialog(
            dialogs::confirm(
                "Revert Commit",
                format!("Create a commit that reverts {short} \"{}\"?", c.subject),
                Op::Revert(vec![c.hash.clone()]),
                false,
            )
            .expect("dialog"),
        )),
    );
    ui.separator();
    if ui.button("Create Patch…").clicked() {
        ui.close();
        let name = format!("{short}-{}.patch", crate::ui::patch::slug(&c.subject));
        if let Some(dest) = crate::ui::patch::save_patch(&name) {
            pending.push(RowAction::Op(Op::CreatePatch { hashes: vec![c.hash.clone()], dest }));
        }
    }
    if ui.button("Create Bundle…").clicked() {
        ui.close();
        if let Some(dest) = crate::ui::patch::save_bundle(&format!("{short}.bundle")) {
            pending.push(RowAction::Op(Op::CreateBundleAt { dest, tip: c.hash.clone(), base: None, name: format!("bundle-{short}") }));
        }
    }
    ui.separator();
    let rewrite_block = if current.is_none() {
        Some("Not on a branch".to_string())
    } else if let Some(b) = head_only_block(checkout_first) {
        Some(b)
    } else if c.parents.len() > 1 {
        Some(format!("Selected commit has {} parents", c.parents.len()))
    } else {
        busy_reason(repo_state, "rewrite history")
    };
    let rewrite = |ui: &mut egui::Ui, label: &str, a: RowAction, out: &mut Option<RowAction>| {
        let mut resp = ui.add_enabled(rewrite_block.is_none(), egui::Button::new(label));
        if let Some(reason) = &rewrite_block {
            resp = resp.on_disabled_hover_text(reason);
        }
        if resp.clicked() {
            *out = Some(a);
            ui.close();
        }
    };
    let mut extra_action = None;
    let undo_block = if !is_head {
        Some("Only the latest commit of the branch can be undone".to_string())
    } else if c.parents.len() != 1 {
        Some(format!("Selected commit has {} parents", c.parents.len()))
    } else {
        busy_reason(repo_state, "undo commit")
    };
    let mut undo_action = None;
    let mut resp = ui.add_enabled(undo_block.is_none(), egui::Button::new("Undo Commit"));
    if let Some(reason) = &undo_block {
        resp = resp.on_disabled_hover_text(reason);
    } else {
        resp = resp.on_hover_text("Reset to the parent commit; its changes return to the Changes tab");
    }
    if resp.clicked() {
        undo_action = Some(on_branch(RowAction::Op(Op::UndoCommit(c.hash.clone()))));
        ui.close();
    }
    rewrite(ui, "Edit Commit Message…", RowAction::EditMessage(c.hash.clone()), &mut extra_action);
    let drop_block = if c.parents.len() != 1 {
        Some(format!("Selected commit has {} parents", c.parents.len()))
    } else {
        busy_reason(repo_state, "drop commit")
    };
    let drop_text = match current {
        Some(cur) => format!("Do you want to drop 1 commit from the '{cur}' branch?"),
        None => "The repository is in the detached HEAD state. Do you want to drop 1 commit?".to_string(),
    };
    let mut drop_action = None;
    let mut resp = ui.add_enabled(drop_block.is_none(), egui::Button::new("Drop Commit"));
    if let Some(reason) = &drop_block {
        resp = resp.on_disabled_hover_text(reason);
    }
    if resp.clicked() {
        drop_action = Some(on_branch(RowAction::Dialog(Dialog::Confirm {
            title: "Drop Commit".into(),
            text: format!("{drop_text}\n\n{short} \"{}\"\n\nThis rewrites history; later commits get new hashes.", c.subject),
            op: Op::DropCommits(vec![c.hash.clone()]),
            danger: true,
            ok: "Drop".into(),
        })));
        ui.close();
    }
    rewrite(ui, "Interactively Rebase from Here…", RowAction::InteractiveRebase(c.hash.clone()), &mut extra_action);
    ui.separator();
    let push_block = if current.is_none() { Some("Not on a branch".to_string()) } else { head_only_block(checkout_first) };
    let mut resp = ui.add_enabled(push_block.is_none(), egui::Button::new("Push up to Here…"));
    if let Some(reason) = &push_block {
        resp = resp.on_disabled_hover_text(reason);
    }
    if resp.clicked() {
        extra_action = Some(RowAction::PushUpTo(c.hash.clone()));
        ui.close();
    }
    if let Some(cur) = current {
        ui.separator();
        act(
            ui,
            &format!("Reset Current Branch ('{cur}') to Here…"),
            on_branch(RowAction::Dialog(Dialog::Reset {
                target: c.hash.clone(),
                label: format!("{short} {}", c.subject),
                mode: ResetMode::Mixed,
            })),
        );
        act(
            ui,
            &format!("Rebase '{cur}' onto Here"),
            on_branch(RowAction::Dialog(
                dialogs::confirm(
                    "Rebase",
                    format!("Rebase '{cur}' onto {short}?"),
                    Op::Rebase { onto: c.hash.clone() },
                    false,
                )
                .expect("dialog"),
            )),
        );
        act(
            ui,
            &format!("Merge into '{cur}'…"),
            on_branch(RowAction::Dialog(Dialog::Merge {
                branch: c.hash.clone(),
                no_ff: false,
                squash: false,
            })),
        );
    }
    if let Some(a) = extra_action {
        actions.push(a);
    }
    if let Some(a) = undo_action {
        actions.push(a);
    }
    if let Some(a) = drop_action {
        actions.push(a);
    }
    actions.extend(pending);
}

/// Why history-rewriting ops are unavailable in the current repo state.
/// Makes `a` run on `branch` (checked out first) when that is not the current checkout.
fn bind(branch: Option<&str>, a: RowAction) -> RowAction {
    match branch {
        Some(b) => RowAction::OnBranch(b.to_string(), Box::new(a)),
        None => a,
    }
}

/// Why a HEAD-only action is unavailable while another branch is the menu's target.
fn head_only_block(checkout_first: Option<&str>) -> Option<String> {
    checkout_first.map(|b| format!("Check out '{b}' first"))
}

fn busy_reason(repo_state: RepoState, what: &str) -> Option<String> {
    let op = match repo_state {
        RepoState::Normal => return None,
        RepoState::Rebasing => "rebase",
        RepoState::Merging => "merge",
        RepoState::CherryPicking => "cherry-pick",
        RepoState::ApplyingPatch => "patch apply",
        _ => "revert",
    };
    Some(format!("Cannot {what} during {op}"))
}

/// Context menu for several selected commits (`commits` is in log order, newest first).
pub(super) fn multi_menu(
    ui: &mut egui::Ui,
    commits: &[&git_core::log::Commit],
    current: Option<&str>,
    checkout_first: Option<&str>,
    repo_state: RepoState,
    actions: &mut Vec<RowAction>,
) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let n = commits.len();
    let list = |max: usize| {
        let mut s: String = commits
            .iter()
            .take(max)
            .map(|c| format!("{} \"{}\"", c.short_hash(), c.subject))
            .collect::<Vec<_>>()
            .join("\n");
        if n > max {
            s.push_str(&format!("\n… and {} more", n - max));
        }
        s
    };
    let mut pending: Vec<RowAction> = Vec::new();
    let mut act = |ui: &mut egui::Ui, label: &str, enabled: Option<String>, a: RowAction| {
        let mut r = ui.add_enabled(enabled.is_none(), egui::Button::new(label));
        if let Some(reason) = &enabled {
            r = r.on_disabled_hover_text(reason);
        }
        if r.clicked() {
            actions.push(a);
            ui.close();
        }
    };
    ui.weak(format!("{n} commits selected"));
    ui.separator();
    act(
        ui,
        "Copy Revision Numbers",
        None,
        RowAction::Copy(commits.iter().map(|c| c.hash.as_str()).collect::<Vec<_>>().join("\n")),
    );
    act(
        ui,
        "Copy Subjects",
        None,
        RowAction::Copy(commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>().join("\n")),
    );
    ui.separator();
    let busy = busy_reason(repo_state, "start another operation");
    // Cherry-pick applies oldest first; revert undoes newest first.
    let oldest_first: Vec<String> = commits.iter().rev().map(|c| c.hash.clone()).collect();
    let newest_first: Vec<String> = commits.iter().map(|c| c.hash.clone()).collect();
    act(
        ui,
        &format!("Cherry-Pick {n} Commits"),
        busy.clone(),
        RowAction::Dialog(
            dialogs::confirm(
                "Cherry-Pick",
                format!("Cherry-pick {n} commits onto the current HEAD (oldest first)?\n\n{}", list(10)),
                Op::CherryPick(oldest_first),
                false,
            )
            .expect("dialog"),
        ),
    );
    act(
        ui,
        &format!("Revert {n} Commits"),
        busy,
        bind(checkout_first, RowAction::Dialog(
            dialogs::confirm(
                "Revert Commits",
                format!("Create {n} commits that revert these (newest first)?\n\n{}", list(10)),
                Op::Revert(newest_first.clone()),
                false,
            )
            .expect("dialog"),
        )),
    );
    ui.separator();
    if ui.button(format!("Create Patch from {n} Commits…")).clicked() {
        ui.close();
        let name = format!("{}-{n}-commits.patch", commits.last().map(|c| c.short_hash()).unwrap_or_default());
        if let Some(dest) = crate::ui::patch::save_patch(&name) {
            pending.push(RowAction::Op(Op::CreatePatch { hashes: commits.iter().rev().map(|c| c.hash.clone()).collect(), dest }));
        }
    }
    if ui.button(format!("Create Bundle of {n} Commits…")).clicked() {
        ui.close();
        let (newest, oldest) = (commits[0], commits[n - 1]);
        if let Some(dest) = crate::ui::patch::save_bundle(&format!("{}.bundle", newest.short_hash())) {
            // Everything after the oldest selected commit's parent, up to the newest.
            let base = oldest.parents.first().cloned();
            pending.push(RowAction::Op(Op::CreateBundleAt {
                dest,
                tip: newest.hash.clone(),
                base,
                name: format!("bundle-{}", newest.short_hash()),
            }));
        }
    }
    let squash_block = commits
        .iter()
        .find(|c| c.parents.len() > 1)
        .map(|c| format!("{} is a merge commit; merge commits cannot be squashed", c.short_hash()))
        .or_else(|| busy_reason(repo_state, "squash commits"));
    act(
        ui,
        &format!("Squash {n} Commits"),
        squash_block,
        bind(checkout_first, RowAction::Dialog(Dialog::Confirm {
            title: "Squash Commits".into(),
            text: format!(
                "Squash {n} commits into one at the position of the oldest? Their messages are combined.\n\n{}\n\nThis rewrites history; later commits get new hashes.",
                list(10)
            ),
            op: Op::SquashCommits(newest_first.clone()),
            danger: true,
            ok: format!("Squash {n}"),
        })),
    );
    let drop_block = commits
        .iter()
        .find(|c| c.parents.len() != 1)
        .map(|c| format!("{} has {} parents; only commits with one parent can be dropped", c.short_hash(), c.parents.len()))
        .or_else(|| busy_reason(repo_state, "drop commits"));
    let drop_text = match current {
        Some(cur) => format!("Do you want to drop {n} commits from the '{cur}' branch?"),
        None => format!("The repository is in the detached HEAD state. Do you want to drop {n} commits?"),
    };
    act(
        ui,
        &format!("Drop {n} Commits"),
        drop_block,
        bind(checkout_first, RowAction::Dialog(Dialog::Confirm {
            title: "Drop Commits".into(),
            text: format!("{drop_text}\n\n{}\n\nThis rewrites history; later commits get new hashes.", list(10)),
            op: Op::DropCommits(newest_first),
            danger: true,
            ok: format!("Drop {n}"),
        })),
    );
    actions.extend(pending);
}
