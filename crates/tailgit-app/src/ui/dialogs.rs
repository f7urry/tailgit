//! Modal dialogs: confirmations and small forms.

use eframe::egui::{self, RichText};
use git_core::content::Source;
use git_core::log::{ChangeKind, Commit, FileChange};
use git_core::ops::{PushOptions, RebaseCommit, ResetMode, TodoAction, TodoItem};

use crate::ops::Op;
use crate::jobs::DiffRequest;
use crate::repo::RepoView;

pub enum Dialog {
    Confirm {
        title: String,
        text: String,
        op: Op,
        danger: bool,
        /// Label of the accept button.
        ok: String,
    },
    /// A checkout was refused because of local changes: rollback, stash and apply, or dismiss.
    CheckoutChanges {
        op: Op,
        details: String,
    },
    NewBranch {
        start: String,
        start_label: String,
        name: String,
        checkout: bool,
    },
    RenameBranch {
        old: String,
        name: String,
    },
    NewTag {
        target: String,
        target_label: String,
        name: String,
        message: String,
    },
    Push {
        remote: String,
        remotes: Vec<String>,
        local: String,
        remote_branch: String,
        set_upstream: bool,
        force: bool,
        tags: bool,
        ahead: u32,
        has_upstream: bool,
        /// Push only up to this commit ("Push up to Here").
        revision: Option<String>,
    },
    EditMessage {
        hash: String,
        label: String,
        message: String,
    },
    InteractiveRebase {
        from: String,
        rows: Vec<RebaseRow>,
    },
    Stash {
        message: String,
        untracked: bool,
        keep_index: bool,
    },
    StashBranch {
        selector: String,
        name: String,
    },
    Reset {
        target: String,
        label: String,
        mode: ResetMode,
    },
    Merge {
        branch: String,
        no_ff: bool,
        squash: bool,
    },
    SetUpstream {
        branch: String,
        upstream: String,
        candidates: Vec<String>,
    },
    /// Git needed HTTPS credentials; retries `op` with them.
    Credentials {
        op: Op,
        host: String,
        user: String,
        secret: String,
        save: bool,
    },
    AddRemote {
        name: String,
        url: String,
        fetch: bool,
        existing: Vec<String>,
    },
    EditRemote {
        old: String,
        name: String,
        url: String,
        push_url: String,
        orig_url: String,
        orig_push: String,
        existing: Vec<String>,
    },
    /// Pick which head of a bundle to fetch, and into which local branch.
    ApplyBundle {
        file: std::path::PathBuf,
        heads: Vec<String>,
        selected: usize,
        branch: String,
    },
    /// Files that differ between `rev` and the working tree; `None` while loading.
    WorktreeDiff {
        rev: String,
        files: Option<Result<Vec<FileChange>, String>>,
    },
    /// Pick a commit of the checked out branch to diff `path` against; `commits` is `None` while loading.
    CompareCommit {
        path: String,
        /// Name of the file in history (differs from `path` for an uncommitted rename).
        old_path: String,
        filter: String,
        commits: Option<Result<Vec<Commit>, String>>,
    },
}

/// One row of the interactive rebase dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

impl RowKind {
    const ALL: [RowKind; 5] = [RowKind::Pick, RowKind::Reword, RowKind::Squash, RowKind::Fixup, RowKind::Drop];
    fn label(self) -> &'static str {
        match self {
            RowKind::Pick => "Pick",
            RowKind::Reword => "Reword",
            RowKind::Squash => "Squash",
            RowKind::Fixup => "Fixup",
            RowKind::Drop => "Drop",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RebaseRow {
    pub commit: RebaseCommit,
    pub kind: RowKind,
    /// Edited message, used when `kind` is Reword.
    pub message: String,
}

/// Interactive rebase dialog for `from` and the commits after it (`list` oldest first).
pub fn rebase_dialog(from: &str, list: Vec<RebaseCommit>) -> Dialog {
    Dialog::InteractiveRebase {
        from: from.to_string(),
        rows: list
            .into_iter()
            .map(|c| RebaseRow { message: c.message.clone(), commit: c, kind: RowKind::Pick })
            .collect(),
    }
}

/// Why the rebase plan is invalid, if it is.
fn rebase_problem(rows: &[RebaseRow]) -> Option<&'static str> {
    let mut kept = false;
    for r in rows {
        match r.kind {
            RowKind::Squash | RowKind::Fixup if !kept => return Some("Squash/Fixup needs a kept commit above it in the list"),
            RowKind::Reword if r.message.trim().is_empty() => return Some("Commit message cannot be empty"),
            RowKind::Drop => {}
            _ => kept = true,
        }
    }
    if !kept {
        return Some("Keep at least one commit, or use Drop Commit instead");
    }
    None
}

pub fn confirm(title: &str, text: impl Into<String>, op: Op, danger: bool) -> Option<Dialog> {
    confirm_with(title, text, op, danger, "OK")
}

/// A confirmation whose accept button reads `ok`.
pub fn confirm_with(title: &str, text: impl Into<String>, op: Op, danger: bool, ok: &str) -> Option<Dialog> {
    Some(Dialog::Confirm {
        title: title.to_string(),
        text: text.into(),
        op,
        danger,
        ok: ok.to_string(),
    })
}

/// Prepares the push dialog for the current branch.
pub fn push_dialog(view: &RepoView) -> Option<Dialog> {
    let data = view.log.data.as_ref()?;
    let branch = data.refs.current_branch()?;
    push_dialog_for(&branch.name, branch.upstream.as_deref(), branch.ahead, &data.refs.remotes)
}

/// Build the push dialog for an arbitrary local branch.
pub fn push_dialog_for(name: &str, upstream: Option<&str>, ahead: u32, remotes: &[String]) -> Option<Dialog> {
    if remotes.is_empty() {
        return None;
    }
    // The remote follows the upstream when there is one; the remote branch
    // always defaults to the local branch name.
    let remote = match upstream {
        Some(up) => remotes
            .iter()
            .filter(|r| up.starts_with(&format!("{r}/")))
            .max_by_key(|r| r.len())
            .cloned()
            .unwrap_or_else(|| remotes[0].clone()),
        None => remotes
            .iter()
            .find(|r| *r == "origin")
            .cloned()
            .unwrap_or_else(|| remotes[0].clone()),
    };
    let remote_branch = name.to_string();
    Some(Dialog::Push {
        remote,
        remotes: remotes.to_vec(),
        local: name.to_string(),
        remote_branch,
        set_upstream: upstream.is_none(),
        force: false,
        tags: false,
        ahead,
        has_upstream: upstream.is_some(),
        revision: None,
    })
}

enum Outcome {
    Keep,
    Close,
    Run(Op),
    OpenDiff(DiffRequest),
}

pub fn show(ctx: &egui::Context, view: &mut RepoView) {
    let Some(mut dialog) = view.dialog.take() else {
        return;
    };
    let mut outcome = Outcome::Keep;
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(24));
    let modal = egui::Modal::new(egui::Id::unique("tailgit_dialog")).frame(frame).show(ctx, |ui| {
        ui.set_min_width(420.0);
        ui.set_max_width(580.0);
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
        outcome = body(ui, &mut dialog);
    });
    if modal.should_close() && matches!(outcome, Outcome::Keep) {
        outcome = Outcome::Close;
    }
    match outcome {
        Outcome::Keep => view.dialog = Some(dialog),
        Outcome::Close => view.dialog_branch = None,
        Outcome::Run(op) => {
            let op = match view.dialog_branch.take() {
                Some(branch) => Op::OnBranch { branch, op: Box::new(op) },
                None => op,
            };
            view.run(op)
        }
        Outcome::OpenDiff(request) => view.open_diff(request),
    }
}

fn buttons(ui: &mut egui::Ui, ok: &str, enabled: bool, danger: bool) -> Option<bool> {
    buttons_ex(ui, ok, enabled, danger, !danger)
}

/// Like [`buttons`]; `enter_accepts` is off for dialogs with a multi-line text field.
fn buttons_ex(ui: &mut egui::Ui, ok: &str, enabled: bool, danger: bool, enter_accepts: bool) -> Option<bool> {
    let mut res = None;
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let mut text = RichText::new(ok);
        if danger {
            text = text.color(crate::theme::sys::red(ui.visuals().dark_mode));
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.add_enabled(enabled, egui::Button::new(text)).clicked() || (enabled && enter && enter_accepts) {
            res = Some(true);
        }
        if ui.button("Cancel").clicked() {
            res = Some(false);
        }
    });
    res
}

fn name_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    let r = ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
    if !r.has_focus() && value.is_empty() {
        r.request_focus();
    }
}

fn body(ui: &mut egui::Ui, dialog: &mut Dialog) -> Outcome {
    let close_or = |r: Option<bool>, op: &dyn Fn() -> Op| match r {
        Some(true) => Outcome::Run(op()),
        Some(false) => Outcome::Close,
        None => Outcome::Keep,
    };
    match dialog {
        Dialog::Confirm {
            title,
            text,
            op,
            danger,
            ok,
        } => {
            ui.heading(title.as_str());
            ui.label(text.as_str());
            let op = op.clone();
            close_or(buttons(ui, ok, true, *danger), &|| op.clone())
        }
        Dialog::CheckoutChanges { op, details } => {
            ui.heading("Local changes prevent checkout");
            ui.label(format!("{}\n\nWhat do you want to do with your changes?", op.title()));
            if !details.is_empty() {
                egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    ui.label(RichText::new(details.as_str()).small().monospace().weak());
                });
            }
            ui.add_space(8.0);
            let mut out = Outcome::Keep;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let red = crate::theme::sys::red(ui.visuals().dark_mode);
                if ui
                    .button(RichText::new("Rollback").color(red))
                    .on_hover_text("Discard all local changes, then checkout")
                    .clicked()
                {
                    out = Outcome::Run(Op::CheckoutWithChanges { checkout: Box::new(op.clone()), rollback: true });
                }
                if ui
                    .button("Force")
                    .on_hover_text("Stash local changes, checkout, then apply the stash")
                    .clicked()
                {
                    out = Outcome::Run(Op::CheckoutWithChanges { checkout: Box::new(op.clone()), rollback: false });
                }
                if ui.button("Dismiss").clicked() {
                    out = Outcome::Close;
                }
            });
            out
        }
        Dialog::NewBranch {
            start,
            start_label,
            name,
            checkout,
        } => {
            ui.heading("New Branch");
            ui.label(format!("From {start_label}"));
            name_field(ui, "Branch name:", name);
            ui.checkbox(checkout, "Checkout branch");
            let r = buttons(ui, "Create", !name.trim().is_empty(), false);
            let (n, s, c) = (name.trim().to_string(), start.clone(), *checkout);
            close_or(r, &|| {
                if c {
                    Op::CheckoutNewBranch {
                        name: n.clone(),
                        start: s.clone(),
                    }
                } else {
                    Op::CreateBranch {
                        name: n.clone(),
                        start: s.clone(),
                    }
                }
            })
        }
        Dialog::RenameBranch { old, name } => {
            ui.heading(format!("Rename {old}"));
            name_field(ui, "New name:", name);
            let r = buttons(ui, "Rename", !name.trim().is_empty() && name.trim() != old, false);
            let (o, n) = (old.clone(), name.trim().to_string());
            close_or(r, &|| Op::RenameBranch {
                old: o.clone(),
                new: n.clone(),
            })
        }
        Dialog::NewTag {
            target,
            target_label,
            name,
            message,
        } => {
            ui.heading("New Tag");
            ui.label(format!("On {target_label}"));
            name_field(ui, "Tag name:", name);
            ui.label("Message (optional, creates an annotated tag):");
            ui.add(egui::TextEdit::multiline(message).desired_rows(3).desired_width(f32::INFINITY));
            let r = buttons(ui, "Create", !name.trim().is_empty(), false);
            let (t, n, m) = (target.clone(), name.trim().to_string(), message.clone());
            close_or(r, &|| Op::CreateTag {
                name: n.clone(),
                target: t.clone(),
                message: m.clone(),
            })
        }
        Dialog::Push {
            remote,
            remotes,
            local,
            remote_branch,
            set_upstream,
            force,
            tags,
            ahead,
            has_upstream,
            revision,
        } => {
            ui.heading("Push Commits");
            if let Some(rev) = revision {
                ui.label(format!("{ahead} commit(s) to push from {local}, up to {}", &rev[..rev.len().min(8)]));
            } else if *has_upstream {
                ui.label(format!("{ahead} commit(s) to push from {local}"));
            } else {
                ui.label(format!("{local} has no upstream yet"));
            }
            egui::Grid::new("push_grid").num_columns(2).spacing([16.0, 12.0]).show(ui, |ui| {
                ui.label("Remote:");
                egui::ComboBox::from_id_salt("push_remote")
                    .selected_text(remote.as_str())
                    .show_ui(ui, |ui| {
                        for r in remotes.iter() {
                            ui.selectable_value(remote, r.clone(), r);
                        }
                    });
                ui.end_row();
                ui.label("Remote branch:");
                ui.text_edit_singleline(remote_branch);
                ui.end_row();
            });
            if revision.is_none() {
                ui.checkbox(set_upstream, "Set upstream (track remote branch)");
            }
            ui.checkbox(tags, "Push tags (--follow-tags)");
            ui.checkbox(force, "Force push (--force-with-lease)");
            let r = buttons(
                ui,
                if *force { "Force Push" } else { "Push" },
                !remote_branch.trim().is_empty(),
                *force,
            );
            let opts = PushOptions {
                remote: remote.clone(),
                local_branch: local.clone(),
                remote_branch: remote_branch.trim().to_string(),
                set_upstream: *set_upstream,
                force_with_lease: *force,
                tags: *tags,
                no_verify: false,
                revision: revision.clone(),
            };
            close_or(r, &|| Op::Push(opts.clone()))
        }
        Dialog::Stash {
            message,
            untracked,
            keep_index,
        } => {
            ui.heading("Stash Changes");
            name_field(ui, "Message:", message);
            ui.checkbox(untracked, "Include untracked files");
            ui.checkbox(keep_index, "Keep staged changes in the index");
            let r = buttons(ui, "Stash", true, false);
            let (m, u, k) = (message.clone(), *untracked, *keep_index);
            close_or(r, &|| Op::StashPush {
                message: m.clone(),
                include_untracked: u,
                keep_index: k,
            })
        }
        Dialog::Credentials { op, host, user, secret, save } => {
            ui.heading("Authentication required");
            ui.label(format!("{} needs credentials for {host}.", op.title()));
            name_field(ui, "Username:", user);
            ui.label("Password or access token:");
            ui.add(egui::TextEdit::singleline(secret).password(true).desired_width(f32::INFINITY));
            ui.checkbox(save, "Remember with git's credential helper");
            let r = buttons(ui, "Continue", !user.trim().is_empty() && !secret.is_empty(), false);
            let (o, h, u, s, v) = (op.clone(), host.clone(), user.trim().to_string(), secret.clone(), *save);
            close_or(r, &|| Op::WithCredentials {
                host: h.clone(),
                user: u.clone(),
                secret: s.clone(),
                save: v,
                op: Box::new(o.clone()),
            })
        }
        Dialog::AddRemote { name, url, fetch, existing } => {
            ui.heading("Add Remote");
            name_field(ui, "Name:", name);
            ui.label("URL:");
            ui.add(egui::TextEdit::singleline(url).desired_width(f32::INFINITY));
            ui.checkbox(fetch, "Fetch after adding");
            let n = name.trim();
            let dup = existing.iter().any(|e| e == n);
            if dup {
                ui.label(RichText::new("A remote with this name already exists").color(crate::theme::sys::red(ui.visuals().dark_mode)));
            }
            let ok = !n.is_empty() && !n.chars().any(char::is_whitespace) && !url.trim().is_empty() && !dup;
            let r = buttons(ui, "Add", ok, false);
            let (n, u, f) = (n.to_string(), url.trim().to_string(), *fetch);
            close_or(r, &|| Op::AddRemote { name: n.clone(), url: u.clone(), fetch: f })
        }
        Dialog::EditRemote { old, name, url, push_url, orig_url, orig_push, existing } => {
            ui.heading(format!("Edit Remote {old}"));
            name_field(ui, "Name:", name);
            ui.label("URL:");
            ui.add(egui::TextEdit::singleline(url).desired_width(f32::INFINITY));
            ui.label("Push URL (optional):");
            ui.add(egui::TextEdit::singleline(push_url).desired_width(f32::INFINITY));
            let n = name.trim();
            let dup = n != old && existing.iter().any(|e| e == n);
            if dup {
                ui.label(RichText::new("A remote with this name already exists").color(crate::theme::sys::red(ui.visuals().dark_mode)));
            }
            let (u, p) = (url.trim(), push_url.trim());
            let changed = n != old || u != orig_url.as_str() || p != orig_push.as_str();
            let ok = !n.is_empty() && !n.chars().any(char::is_whitespace) && !u.is_empty() && !dup && changed;
            let r = buttons(ui, "Save", ok, false);
            let (o, n2) = (old.clone(), n.to_string());
            let url_op = (u != orig_url.as_str()).then(|| u.to_string());
            let push_op = (p != orig_push.as_str() && !p.is_empty()).then(|| p.to_string());
            close_or(r, &|| Op::EditRemote { old: o.clone(), new: n2.clone(), url: url_op.clone(), push_url: push_op.clone() })
        }
        Dialog::StashBranch { selector, name } => {
            ui.heading(format!("Unstash {selector} as branch"));
            name_field(ui, "Branch name:", name);
            let r = buttons(ui, "Create", !name.trim().is_empty(), false);
            let (s, n) = (selector.clone(), name.trim().to_string());
            close_or(r, &|| Op::StashBranch {
                name: n.clone(),
                selector: s.clone(),
            })
        }
        Dialog::EditMessage { hash, label, message } => {
            ui.heading("Edit Commit Message");
            ui.label(label.as_str());
            ui.add(egui::TextEdit::multiline(message).desired_width(f32::INFINITY).desired_rows(8).font(egui::TextStyle::Monospace));
            ui.label(RichText::new("Changing an older commit rewrites history; later commits get new hashes.").weak());
            let r = buttons_ex(ui, "OK", !message.trim().is_empty(), false, false);
            let (h, m) = (hash.clone(), message.clone());
            close_or(r, &|| Op::EditMessage { hash: h.clone(), message: m.clone() })
        }
        Dialog::InteractiveRebase { from, rows } => {
            ui.set_min_width(560.0);
            ui.heading("Interactive Rebase");
            ui.label(format!("{} commit(s), oldest first. Reorder with ▲▼.", rows.len()));
            let mut swap: Option<(usize, usize)> = None;
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                let n = rows.len();
                for (i, row) in rows.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(i > 0, egui::Button::new("▲").small()).clicked() {
                            swap = Some((i, i - 1));
                        }
                        if ui.add_enabled(i + 1 < n, egui::Button::new("▼").small()).clicked() {
                            swap = Some((i, i + 1));
                        }
                        egui::ComboBox::from_id_salt(("rebase_kind", &row.commit.hash))
                            .width(80.0)
                            .selected_text(row.kind.label())
                            .show_ui(ui, |ui| {
                                for k in RowKind::ALL {
                                    ui.selectable_value(&mut row.kind, k, k.label());
                                }
                            });
                        ui.monospace(&row.commit.hash[..row.commit.hash.len().min(8)]);
                        let mut subj = RichText::new(&row.commit.subject);
                        if row.kind == RowKind::Drop {
                            subj = subj.strikethrough().weak();
                        }
                        ui.label(subj);
                    });
                    if row.kind == RowKind::Reword {
                        ui.add(
                            egui::TextEdit::multiline(&mut row.message)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3)
                                .font(egui::TextStyle::Monospace),
                        );
                    }
                }
            });
            if let Some((a, b)) = swap {
                rows.swap(a, b);
            }
            let problem = rebase_problem(rows);
            if let Some(p) = problem {
                ui.label(RichText::new(p).color(crate::theme::sys::red(ui.visuals().dark_mode)));
            } else {
                ui.label(RichText::new("This rewrites history; rewritten commits get new hashes.").weak());
            }
            let r = buttons_ex(ui, "Start Rebasing", problem.is_none(), false, false);
            let from = from.clone();
            let items: Vec<TodoItem> = rows
                .iter()
                .map(|r| TodoItem {
                    hash: r.commit.hash.clone(),
                    action: match r.kind {
                        RowKind::Pick => TodoAction::Pick,
                        RowKind::Reword if r.message == r.commit.message => TodoAction::Pick,
                        RowKind::Reword => TodoAction::Reword(r.message.clone()),
                        RowKind::Squash => TodoAction::Squash,
                        RowKind::Fixup => TodoAction::Fixup,
                        RowKind::Drop => TodoAction::Drop,
                    },
                })
                .collect();
            close_or(r, &|| Op::InteractiveRebase { from: from.clone(), items: items.clone() })
        }
        Dialog::Reset { target, label, mode } => {
            ui.heading("Reset Current Branch");
            ui.label(format!("Reset HEAD to {label}"));
            ui.add_space(4.0);
            for (m, title, help) in [
                (ResetMode::Soft, "Soft", "Keep all changes, staged"),
                (ResetMode::Mixed, "Mixed", "Keep changes in the working tree, unstaged"),
                (ResetMode::Hard, "Hard", "Discard all local changes"),
                (ResetMode::Keep, "Keep", "Keep local changes not touched by the reset"),
            ] {
                ui.radio_value(mode, m, format!("{title} — {help}"));
            }
            let danger = *mode == ResetMode::Hard;
            let r = buttons(ui, "Reset", true, danger);
            let (t, m) = (target.clone(), *mode);
            close_or(r, &|| Op::Reset {
                target: t.clone(),
                mode: m,
            })
        }
        Dialog::Merge {
            branch,
            no_ff,
            squash,
        } => {
            ui.heading(format!("Merge {branch} into current branch"));
            ui.checkbox(no_ff, "Always create a merge commit (--no-ff)");
            ui.checkbox(squash, "Squash (--squash)");
            let r = buttons(ui, "Merge", true, false);
            let (b, n, s) = (branch.clone(), *no_ff, *squash);
            close_or(r, &|| Op::Merge {
                branch: b.clone(),
                no_ff: n,
                squash: s,
            })
        }
        Dialog::WorktreeDiff { rev, files } => {
            ui.heading(format!("Diff of '{rev}' with Working Tree"));
            let mut out = Outcome::Keep;
            match files {
                None => {
                    ui.weak("Loading…");
                }
                Some(Err(e)) => {
                    ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e.as_str());
                }
                Some(Ok(list)) if list.is_empty() => {
                    ui.weak("No differences.");
                }
                Some(Ok(list)) => {
                    ui.weak(format!("{} file(s) differ. Click a file to see its diff.", list.len()));
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for c in list.iter() {
                            if crate::ui::file_label(ui, c.kind, &c.path, false).clicked() {
                                let old = if c.kind == ChangeKind::Added {
                                    Source::Empty
                                } else {
                                    Source::Revision(rev.clone())
                                };
                                let new = if c.kind == ChangeKind::Deleted {
                                    Source::Empty
                                } else {
                                    Source::WorkTree
                                };
                                out = Outcome::OpenDiff(DiffRequest {
                                    full: false,
                                    title: c.path.clone(),
                                    old,
                                    old_path: c.old_path.clone().unwrap_or_else(|| c.path.clone()),
                                    new,
                                    new_path: c.path.clone(),
                                });
                            }
                        }
                    });
                }
            }
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                out = Outcome::Close;
            }
            out
        }
        Dialog::CompareCommit { path, old_path, filter, commits } => {
            ui.heading("Compare with Other Commit");
            ui.add(egui::Label::new(RichText::new(path.as_str()).weak()).truncate());
            let mut out = Outcome::Keep;
            match commits {
                None => {
                    ui.weak("Loading…");
                }
                Some(Err(e)) => {
                    ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e.as_str());
                }
                Some(Ok(list)) if list.is_empty() => {
                    ui.weak("This branch has no commits yet.");
                }
                Some(Ok(list)) => {
                    ui.add(egui::TextEdit::singleline(filter).hint_text("Filter by message, author or hash").desired_width(f32::INFINITY))
                        .request_focus();
                    let needle = filter.trim().to_lowercase();
                    egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for c in list.iter().filter(|c| {
                            needle.is_empty()
                                || c.hash.starts_with(&needle)
                                || c.subject.to_lowercase().contains(&needle)
                                || c.author_name.to_lowercase().contains(&needle)
                        }) {
                            let text = format!(
                                "{}  {}\n{} · {}",
                                c.short_hash(),
                                c.subject,
                                c.author_name,
                                crate::ui::format_full_time(c.author_time)
                            );
                            if ui.add(egui::Button::new(text).frame_when_inactive(false).truncate()).clicked() {
                                out = Outcome::OpenDiff(DiffRequest {
                                    full: false,
                                    title: format!("{path} (vs {})", c.short_hash()),
                                    old: Source::Revision(c.hash.clone()),
                                    old_path: old_path.clone(),
                                    new: Source::WorkTree,
                                    new_path: path.clone(),
                                });
                            }
                        }
                    });
                }
            }
            ui.add_space(8.0);
            if ui.button("Cancel").clicked() {
                out = Outcome::Close;
            }
            out
        }
        Dialog::ApplyBundle { file, heads, selected, branch } => {
            ui.heading("Apply Bundle");
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(name).weak());
            ui.label("Branch in bundle:");
            let before = *selected;
            egui::ComboBox::from_id_salt("bundle_head")
                .selected_text(heads.get(*selected).map(String::as_str).unwrap_or(""))
                .width(300.0)
                .show_ui(ui, |ui| {
                    for (i, h) in heads.iter().enumerate() {
                        ui.selectable_value(selected, i, h);
                    }
                });
            if *selected != before {
                *branch = crate::ui::patch::branch_from_ref(&heads[*selected]);
            }
            ui.label("Into local branch:");
            ui.add(egui::TextEdit::singleline(branch).desired_width(300.0));
            ui.label(RichText::new("An existing branch is only updated if it fast-forwards.").small().weak());
            let r = buttons(ui, "Apply", !branch.trim().is_empty(), false);
            let op = Op::ApplyBundle { file: file.clone(), head: heads[*selected].clone(), branch: branch.trim().to_string() };
            close_or(r, &|| op.clone())
        }
        Dialog::SetUpstream {
            branch,
            upstream,
            candidates,
        } => {
            ui.heading(format!("Set upstream of {branch}"));
            egui::ComboBox::from_id_salt("upstream_pick")
                .selected_text(upstream.as_str())
                .width(300.0)
                .show_ui(ui, |ui| {
                    for c in candidates.iter() {
                        ui.selectable_value(upstream, c.clone(), c);
                    }
                });
            ui.add_space(4.0);
            ui.label("Or type an upstream (e.g. origin/main):");
            ui.add(
                egui::TextEdit::singleline(upstream)
                    .hint_text("remote/branch")
                    .desired_width(300.0),
            );
            *upstream = upstream.trim().to_string();
            let r = buttons(ui, "Set", !upstream.is_empty(), false);
            let (b, u) = (branch.clone(), upstream.clone());
            match r {
                Some(true) => Outcome::Run(Op::SetUpstream {
                    branch: b,
                    upstream: u,
                }),
                Some(false) => Outcome::Close,
                None => Outcome::Keep,
            }
        }
    }
}
