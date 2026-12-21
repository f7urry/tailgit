//! Repository state detection (normal / merging / rebasing / cherry-picking / reverting),
//! like git4idea's `GitRepositoryReader.readState`.

use crate::runner::Git;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoState {
    Normal,
    Merging,
    Rebasing,
    CherryPicking,
    Reverting,
    ApplyingPatch,
}

impl RepoState {
    pub fn label(self) -> &'static str {
        match self {
            RepoState::Normal => "",
            RepoState::Merging => "Merging",
            RepoState::Rebasing => "Rebasing",
            RepoState::CherryPicking => "Cherry-picking",
            RepoState::Reverting => "Reverting",
            RepoState::ApplyingPatch => "Applying patch",
        }
    }
}

pub fn read_state(git: &Git) -> RepoState {
    let d = git.git_dir();
    if d.join("rebase-apply").join("applying").is_file() {
        RepoState::ApplyingPatch
    } else if d.join("rebase-merge").is_dir() || d.join("rebase-apply").is_dir() {
        RepoState::Rebasing
    } else if d.join("MERGE_HEAD").is_file() {
        RepoState::Merging
    } else if d.join("CHERRY_PICK_HEAD").is_file() {
        RepoState::CherryPicking
    } else if d.join("REVERT_HEAD").is_file() {
        RepoState::Reverting
    } else if d.join("sequencer").is_dir() {
        // A multi-commit cherry-pick/revert whose stopped commit was resolved with a plain
        // `git commit`: the *_HEAD file is gone but the remaining picks are still queued.
        let todo = std::fs::read_to_string(d.join("sequencer").join("todo")).unwrap_or_default();
        let first = todo.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'));
        match first.and_then(|l| l.split_whitespace().next()) {
            Some("revert") | Some("r") => RepoState::Reverting,
            _ => RepoState::CherryPicking,
        }
    } else {
        RepoState::Normal
    }
}
