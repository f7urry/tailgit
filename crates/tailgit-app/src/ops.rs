//! Write operations the UI can request. Each runs on a worker thread.

use git_core::ops::{self, PullMode, PushOptions, ResetMode, TodoItem};
use git_core::partial::{self, LineKey, PartialKind};
use git_core::{conflicts, stash, Git, Result};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum Op {
    Checkout(String),
    CheckoutDetached(String),
    CheckoutTracking { local: String, remote: String },
    CheckoutNewBranch { name: String, start: String },
    /// A checkout blocked by local changes, retried after dealing with them:
    /// `rollback` discards them; otherwise they are stashed and re-applied afterwards.
    CheckoutWithChanges { checkout: Box<Op>, rollback: bool },
    /// Check out `branch` (unless already on it), then run `op` there: history-rewriting
    /// actions chosen on a branch that is selected but not checked out.
    OnBranch { branch: String, op: Box<Op> },
    CreateBranch { name: String, start: String },
    DeleteBranch { name: String, force: bool },
    DeleteRemoteBranch { remote: String, branch: String },
    RenameBranch { old: String, new: String },
    SetUpstream { branch: String, upstream: String },
    UnsetUpstream { branch: String },
    CreateTag { name: String, target: String, message: String },
    DeleteTag(String),
    PushTag { remote: String, tag: String },
    Merge { branch: String, no_ff: bool, squash: bool },
    MergeContinue,
    MergeAbort,
    Rebase { onto: String },
    DropCommits(Vec<String>),
    UndoDrop { old_head: String, new_head: String },
    /// Squash these commits into one at the position of the oldest.
    SquashCommits(Vec<String>),
    /// Reset HEAD to its parent; the commit's changes return to the Changes tab.
    UndoCommit(String),
    EditMessage { hash: String, message: String },
    /// Rewrite `from` and every later commit following `items` (new order, oldest first).
    InteractiveRebase { from: String, items: Vec<TodoItem> },
    RebaseContinue,
    RebaseSkip,
    RebaseAbort,
    CherryPick(Vec<String>),
    CherryPickContinue,
    CherryPickSkip,
    CherryPickAbort,
    Revert(Vec<String>),
    RevertContinue,
    RevertAbort,
    Reset { target: String, mode: ResetMode },
    /// Retry `op` after supplying HTTPS credentials for `host` (optionally saved to the helper).
    WithCredentials { host: String, user: String, secret: String, save: bool, op: Box<Op> },
    Fetch,
    FetchRemote(String),
    AddRemote { name: String, url: String, fetch: bool },
    RemoveRemote(String),
    /// Rename and/or change URLs; `None`/unchanged parts are skipped by the dialog.
    EditRemote { old: String, new: String, url: Option<String>, push_url: Option<String> },
    PruneRemote(String),
    SetRemoteHead(String),
    Pull(PullMode),
    Push(PushOptions),
    UpdateBranch { branch: String, remote: String, remote_branch: String, current: bool },
    Stage(Vec<String>),
    StageAll,
    Unstage(Vec<String>),
    Rollback(Vec<String>),
    /// Undo one commit's change to these files (old and new path) in the work tree.
    RevertFileChange { hash: String, paths: Vec<String> },
    /// Restore a file to its content at `rev` (deletes it if absent there).
    CheckoutFileAt { rev: String, path: String },
    DeleteUntracked(Vec<String>),
    Commit { message: String, amend: bool, push_after: bool },
    StashPush { message: String, include_untracked: bool, keep_index: bool },
    StashApply { selector: String, index: bool },
    StashPop { selector: String, index: bool },
    StashDrop(String),
    StashBranch { name: String, selector: String },
    AcceptSide { paths: Vec<String>, yours: bool },
    WriteResolved { path: String, content: Vec<u8> },
    /// Save the partial merge result without marking the file resolved.
    SaveResult { path: String, content: Vec<u8> },
    /// Resolve every conflict that can be resolved automatically.
    ResolveSimple { paths: Vec<String> },
    /// Stage / unstage / roll back selected lines. `old`/`new` are the contents the
    /// selection was made on, so a stale selection is refused.
    PartialLines {
        kind: PartialKind,
        path: String,
        keys: Vec<LineKey>,
        old: Option<Vec<u8>>,
        new: Option<Vec<u8>>,
    },
    /// Save these commits (oldest first) as one mbox patch file.
    CreatePatch { hashes: Vec<String>, dest: PathBuf },
    /// Save local changes to tracked files as a diff.
    CreatePatchFromChanges { staged_only: bool, dest: PathBuf },
    ApplyPatch(PathBuf),
    AmContinue,
    AmSkip,
    AmAbort,
    CreateBundle { dest: PathBuf, revs: Vec<String> },
    /// Bundle commit `tip` (only `base..tip` when given) as branch `name`.
    CreateBundleAt { dest: PathBuf, tip: String, base: Option<String>, name: String },
    /// Fetch `head` from a bundle file into local branch `branch`.
    ApplyBundle { file: PathBuf, head: String, branch: String },
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn short(s: &str) -> &str {
    if s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        &s[..8]
    } else {
        s
    }
}

impl Op {
    /// True for ops that switch HEAD and can be refused because of local changes.
    pub fn is_checkout(&self) -> bool {
        matches!(
            self,
            Op::Checkout(_) | Op::CheckoutDetached(_) | Op::CheckoutTracking { .. } | Op::CheckoutNewBranch { .. }
                | Op::OnBranch { .. }
        )
    }

    /// The operation itself, looking through an `OnBranch` wrapper.
    pub fn inner(&self) -> &Op {
        match self {
            Op::OnBranch { op, .. } | Op::WithCredentials { op, .. } => op.inner(),
            o => o,
        }
    }

    /// The operation without any credentials wrapper.
    pub fn without_credentials(&self) -> &Op {
        match self {
            Op::WithCredentials { op, .. } => op.without_credentials(),
            o => o,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Op::Checkout(r) => format!("Checkout {}", short(r)),
            Op::CheckoutDetached(r) => format!("Checkout revision {}", short(r)),
            Op::CheckoutTracking { local, remote } => format!("Checkout {remote} as {local}"),
            Op::CheckoutNewBranch { name, .. } => format!("Create and checkout {name}"),
            Op::CheckoutWithChanges { checkout, rollback } => {
                format!("{} ({})", checkout.title(), if *rollback { "rollback changes" } else { "stash and apply" })
            }
            Op::OnBranch { branch, op } => format!("{} on {branch}", op.title()),
            Op::CreateBranch { name, .. } => format!("Create branch {name}"),
            Op::DeleteBranch { name, .. } => format!("Delete branch {name}"),
            Op::DeleteRemoteBranch { remote, branch } => format!("Delete {remote}/{branch}"),
            Op::RenameBranch { old, new } => format!("Rename {old} to {new}"),
            Op::SetUpstream { branch, upstream } => format!("Track {upstream} from {branch}"),
            Op::UnsetUpstream { branch } => format!("Unset upstream of {branch}"),
            Op::CreateTag { name, .. } => format!("Create tag {name}"),
            Op::DeleteTag(n) => format!("Delete tag {n}"),
            Op::PushTag { tag, .. } => format!("Push tag {tag}"),
            Op::Merge { branch, .. } => format!("Merge {}", short(branch)),
            Op::MergeContinue => "Conclude merge".into(),
            Op::MergeAbort => "Abort merge".into(),
            Op::Rebase { onto } => format!("Rebase onto {}", short(onto)),
            Op::DropCommits(h) if h.len() == 1 => format!("Drop commit {}", short(&h[0])),
            Op::DropCommits(h) => format!("Drop {} commits", h.len()),
            Op::UndoDrop { .. } => "Undo drop".into(),
            Op::SquashCommits(h) => format!("Squash {} commits", h.len()),
            Op::UndoCommit(h) => format!("Undo commit {}", short(h)),
            Op::EditMessage { hash, .. } => format!("Edit message of {}", short(hash)),
            Op::InteractiveRebase { from, .. } => format!("Interactive rebase from {}", short(from)),
            Op::RebaseContinue => "Continue rebase".into(),
            Op::RebaseSkip => "Skip commit".into(),
            Op::RebaseAbort => "Abort rebase".into(),
            Op::CherryPick(h) => format!("Cherry-pick {} commit(s)", h.len()),
            Op::CherryPickContinue => "Continue cherry-pick".into(),
            Op::CherryPickSkip => "Skip cherry-pick".into(),
            Op::CherryPickAbort => "Abort cherry-pick".into(),
            Op::Revert(h) => format!("Revert {} commit(s)", h.len()),
            Op::RevertContinue => "Continue revert".into(),
            Op::RevertAbort => "Abort revert".into(),
            Op::Reset { target, mode } => format!("Reset ({mode:?}) to {}", short(target)),
            Op::Fetch => "Fetch".into(),
            Op::WithCredentials { op, .. } => op.title(),
            Op::FetchRemote(r) => format!("Fetch {r}"),
            Op::AddRemote { name, .. } => format!("Add remote {name}"),
            Op::RemoveRemote(r) => format!("Remove remote {r}"),
            Op::EditRemote { old, .. } => format!("Edit remote {old}"),
            Op::PruneRemote(r) => format!("Prune {r}"),
            Op::SetRemoteHead(r) => format!("Set default branch of {r}"),
            Op::Pull(m) => format!("Pull ({m:?})"),
            Op::UpdateBranch { branch, .. } => format!("Update {branch}"),
            Op::Push(o) => format!("Push {} to {}/{}", o.local_branch, o.remote, o.remote_branch),
            Op::Stage(p) => format!("Stage {} file(s)", p.len()),
            Op::StageAll => "Stage all".into(),
            Op::Unstage(p) => format!("Unstage {} file(s)", p.len()),
            Op::Rollback(p) => format!("Rollback {} file(s)", p.len()),
            Op::RevertFileChange { hash, paths } => {
                format!("Revert {} in {}", paths.last().map(String::as_str).unwrap_or(""), short(hash))
            }
            Op::CheckoutFileAt { rev, path } => format!("Get {path} from {}", short(rev)),
            Op::DeleteUntracked(p) => format!("Delete {} file(s)", p.len()),
            Op::Commit { amend, .. } => if *amend { "Amend commit" } else { "Commit" }.into(),
            Op::StashPush { .. } => "Stash changes".into(),
            Op::StashApply { selector, .. } => format!("Apply {selector}"),
            Op::StashPop { selector, .. } => format!("Pop {selector}"),
            Op::StashDrop(s) => format!("Drop {s}"),
            Op::StashBranch { name, .. } => format!("Unstash as branch {name}"),
            Op::AcceptSide { yours, .. } => {
                if *yours { "Accept yours" } else { "Accept theirs" }.into()
            }
            Op::WriteResolved { path, .. } => format!("Resolve {path}"),
            Op::SaveResult { path, .. } => format!("Save {path}"),
            Op::ResolveSimple { .. } => "Resolve simple conflicts".into(),
            Op::PartialLines { kind, path, keys, .. } => {
                let verb = match kind {
                    PartialKind::Stage => "Stage",
                    PartialKind::Unstage => "Unstage",
                    PartialKind::Rollback => "Roll back",
                };
                format!("{verb} {} line(s) of {path}", keys.len())
            }
            Op::CreatePatch { hashes, .. } => format!("Create patch from {} commit(s)", hashes.len()),
            Op::CreatePatchFromChanges { .. } => "Create patch from changes".into(),
            Op::ApplyPatch(f) => format!("Apply patch {}", file_name(f)),
            Op::AmContinue => "Continue applying patch".into(),
            Op::AmSkip => "Skip patch".into(),
            Op::AmAbort => "Abort applying patch".into(),
            Op::CreateBundle { dest, .. } | Op::CreateBundleAt { dest, .. } => format!("Create bundle {}", file_name(dest)),
            Op::ApplyBundle { branch, .. } => format!("Apply bundle into {branch}"),
        }
    }

    pub fn run(self, git: &Git, progress: &mut dyn FnMut(&str)) -> Result<String> {
        match self {
            Op::Checkout(r) => ops::checkout(git, &r),
            Op::CheckoutDetached(r) => ops::checkout_detached(git, &r),
            Op::CheckoutTracking { local, remote } => ops::checkout_tracking(git, &local, &remote),
            Op::CheckoutNewBranch { name, start } => ops::checkout_new_branch(git, &name, &start),
            Op::CheckoutWithChanges { checkout, rollback } => {
                if rollback {
                    ops::reset(git, "HEAD", ResetMode::Hard)?;
                    checkout.run(git, progress)
                } else {
                    stash::push(git, "tailgit: auto-stash before checkout", false, false)?;
                    let out = match checkout.run(git, progress) {
                        Ok(out) => out,
                        Err(e) => {
                            // Checkout failed: put the changes back where they were.
                            let _ = stash::pop(git, "stash@{0}", false);
                            return Err(e);
                        }
                    };
                    let applied = stash::pop(git, "stash@{0}", false)?;
                    Ok(format!("{out}\n{applied}"))
                }
            }
            Op::OnBranch { branch, op } => {
                let on_it = git.read(&["rev-parse", "--abbrev-ref", "HEAD"]).is_ok_and(|h| h.trim() == branch);
                if !on_it {
                    ops::checkout(git, &branch)?;
                }
                op.run(git, progress)
            }
            Op::CreateBranch { name, start } => ops::create_branch(git, &name, &start),
            Op::DeleteBranch { name, force } => ops::delete_branch(git, &name, force),
            Op::DeleteRemoteBranch { remote, branch } => ops::delete_remote_branch(git, &remote, &branch),
            Op::RenameBranch { old, new } => ops::rename_branch(git, &old, &new),
            Op::SetUpstream { branch, upstream } => ops::set_upstream(git, &branch, &upstream),
            Op::UnsetUpstream { branch } => ops::unset_upstream(git, &branch),
            Op::CreateTag { name, target, message } => {
                ops::create_tag(git, &name, &target, Some(message.as_str()))
            }
            Op::DeleteTag(n) => ops::delete_tag(git, &n),
            Op::PushTag { remote, tag } => ops::push_tag(git, &remote, &tag),
            Op::Merge { branch, no_ff, squash } => ops::merge(git, &branch, no_ff, squash),
            Op::MergeContinue => ops::merge_continue(git),
            Op::MergeAbort => ops::merge_abort(git),
            Op::Rebase { onto } => ops::rebase(git, &onto),
            Op::DropCommits(h) => ops::drop_commits(git, &h),
            Op::UndoDrop { old_head, new_head } => ops::undo_drop(git, &old_head, &new_head),
            Op::SquashCommits(h) => ops::squash_commits(git, &h, None),
            Op::UndoCommit(h) => ops::undo_commit(git, &h),
            Op::EditMessage { hash, message } => ops::edit_commit_message(git, &hash, &message),
            Op::InteractiveRebase { from, items } => ops::interactive_rebase(git, &from, &items),
            Op::RebaseContinue => ops::rebase_continue(git),
            Op::RebaseSkip => ops::rebase_skip(git),
            Op::RebaseAbort => ops::rebase_abort(git),
            Op::CherryPick(h) => ops::cherry_pick(git, &h, true),
            Op::CherryPickContinue => ops::cherry_pick_continue(git),
            Op::CherryPickSkip => ops::cherry_pick_skip(git),
            Op::CherryPickAbort => ops::cherry_pick_abort(git),
            Op::Revert(h) => ops::revert(git, &h),
            Op::RevertContinue => ops::revert_continue(git),
            Op::RevertAbort => ops::revert_abort(git),
            Op::Reset { target, mode } => ops::reset(git, &target, mode),
            Op::Fetch => ops::fetch(git, None, progress),
            Op::WithCredentials { host, user, secret, save, op } => {
                let c = git_core::runner::Credentials { host, user, secret };
                git.set_credentials(c.clone())?;
                if save {
                    git.save_credentials(&c)?;
                }
                op.run(git, progress)
            }
            Op::FetchRemote(r) => ops::fetch(git, Some(&r), progress),
            Op::AddRemote { name, url, fetch } => {
                let out = ops::add_remote(git, &name, &url)?;
                if fetch {
                    ops::fetch(git, Some(&name), progress)
                } else {
                    Ok(out)
                }
            }
            Op::RemoveRemote(r) => ops::remove_remote(git, &r),
            Op::EditRemote { old, new, url, push_url } => {
                let mut out = String::new();
                if old != new {
                    out.push_str(&ops::rename_remote(git, &old, &new)?);
                }
                if let Some(u) = url {
                    out.push_str(&ops::set_remote_url(git, &new, &u, false)?);
                }
                if let Some(u) = push_url {
                    out.push_str(&ops::set_remote_url(git, &new, &u, true)?);
                }
                Ok(out)
            }
            Op::PruneRemote(r) => ops::prune_remote(git, &r),
            Op::SetRemoteHead(r) => ops::set_remote_head(git, &r),
            Op::Pull(mode) => ops::pull(git, mode, progress),
            Op::Push(o) => ops::push(git, &o, progress),
            Op::UpdateBranch { branch, remote, remote_branch, current } => {
                ops::update_branch(git, &branch, &remote, &remote_branch, current, progress)
            }
            Op::Stage(p) => ops::stage(git, &p),
            Op::StageAll => ops::stage_all(git),
            Op::Unstage(p) => ops::unstage(git, &p),
            Op::Rollback(p) => ops::rollback(git, &p),
            Op::RevertFileChange { hash, paths } => ops::revert_file_change(git, &hash, &paths),
            Op::CheckoutFileAt { rev, path } => ops::checkout_file_at(git, &rev, &path),
            Op::DeleteUntracked(p) => ops::delete_untracked(git, &p),
            Op::Commit { message, amend, .. } => ops::commit(git, &message, amend, false),
            Op::StashPush { message, include_untracked, keep_index } => {
                stash::push(git, &message, include_untracked, keep_index)
            }
            Op::StashApply { selector, index } => stash::apply(git, &selector, index),
            Op::StashPop { selector, index } => stash::pop(git, &selector, index),
            Op::StashDrop(s) => stash::drop(git, &s),
            Op::StashBranch { name, selector } => stash::branch(git, &name, &selector),
            Op::AcceptSide { paths, yours } => conflicts::accept_side(git, &paths, yours),
            Op::WriteResolved { path, content } => conflicts::write_resolved(git, &path, &content),
            Op::SaveResult { path, content } => conflicts::write_result(git, &path, &content),
            Op::ResolveSimple { paths } => conflicts::resolve_simple(git, &paths),
            Op::PartialLines { kind, path, keys, old, new } => {
                partial::apply(git, kind, &path, &keys, old.as_deref(), new.as_deref())
            }
            Op::CreatePatch { hashes, dest } => ops::create_patch_from_commits(git, &hashes, &dest),
            Op::CreatePatchFromChanges { staged_only, dest } => ops::create_patch_from_changes(git, staged_only, &dest),
            Op::ApplyPatch(f) => ops::apply_patch(git, &f),
            Op::AmContinue => ops::am_continue(git),
            Op::AmSkip => ops::am_skip(git),
            Op::AmAbort => ops::am_abort(git),
            Op::CreateBundle { dest, revs } => ops::create_bundle(git, &dest, &revs),
            Op::CreateBundleAt { dest, tip, base, name } => ops::create_bundle_at(git, &dest, &tip, base.as_deref(), &name),
            Op::ApplyBundle { file, head, branch } => ops::apply_bundle(git, &file, &head, &branch),
        }
    }
}
