//! Background work: every git call runs off the UI thread and reports back as a [`Msg`].

use std::collections::HashMap;

use crossbeam_channel::Sender;
use eframe::egui;
use git_core::conflicts::{ConflictFile, UnmergedPath};
use git_core::merge_context::MergeContext;
use git_core::content::{self, Source, TextDiffResult};
use git_core::log::{Commit, CommitDetails, FileChange, LogFilter};
use git_core::refs::{self, RefLabel, Refs};
use git_core::repo_state::{self, RepoState};
use git_core::stash::Stash;
use git_core::status::StatusEntry;
use git_core::Git;
use log_graph::Graph;

use crate::ops::Op;

pub struct LogData {
    pub refs: Refs,
    pub labels: HashMap<String, Vec<RefLabel>>,
    pub commits: Vec<Commit>,
    pub graph: Graph,
    pub index: HashMap<String, usize>,
    pub truncated: bool,
    /// Commits on HEAD not yet on its upstream (shown with an "Unpushed" mark).
    pub unpushed: std::collections::HashSet<String>,
}

#[derive(Clone)]
pub struct DiffData {
    pub old_label: String,
    pub new_label: String,
    pub diff: TextDiffResult,
    /// Raw contents the diff was computed from (used to validate partial staging).
    pub old_bytes: Option<Vec<u8>>,
    pub new_bytes: Option<Vec<u8>>,
}

/// Context lines that cover any file the diff accepts.
const WHOLE_FILE: usize = 1 << 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRequest {
    pub title: String,
    pub old: Source,
    pub old_path: String,
    pub new: Source,
    pub new_path: String,
    /// Keep every unchanged line in the unified view instead of folding them.
    pub full: bool,
}

/// Workspace overview numbers that the status does not carry.
#[derive(Debug, Clone, Copy, Default)]
pub struct Overview {
    pub stat: git_core::status::ShortStat,
    /// `FETCH_HEAD` time, seconds since epoch.
    pub last_fetch: Option<i64>,
}

/// One verbose Output entry produced off the UI thread.
pub enum TraceLine {
    Command(git_core::runner::TraceEvent),
    BatchBegin(String),
    BatchEnd { title: String, ok: bool, elapsed: std::time::Duration },
}

thread_local! {
    /// Commands collected while an operation runs on this thread.
    static BATCH: std::cell::RefCell<Option<Vec<git_core::runner::TraceEvent>>> = const { std::cell::RefCell::new(None) };
}

/// Sends every git command to the Output panel while `verbose` is set.
pub fn install_trace(git: &Git, tx: Sender<Msg>, ctx: egui::Context, verbose: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    git.set_trace(Some(std::sync::Arc::new(move |e: &git_core::runner::TraceEvent| {
        if !verbose.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let batched = BATCH.with(|b| match b.borrow_mut().as_mut() {
            Some(v) => {
                v.push(e.clone());
                true
            }
            None => false,
        });
        if !batched {
            let _ = tx.send(Msg::GitTrace(vec![TraceLine::Command(e.clone())]));
            ctx.request_repaint();
        }
    })));
}

/// How far back the compare dialog lists commits.
const COMPARE_COMMITS: usize = 500;

pub enum Msg {
    Log {
        generation: u64,
        /// Result for the branch split panel rather than the main log.
        split: bool,
        result: Result<Box<LogData>, String>,
    },
    Details {
        hash: String,
        result: Result<CommitDetails, String>,
    },
    Containing {
        hash: String,
        result: Result<Vec<String>, String>,
    },
    Diff {
        request: DiffRequest,
        result: Result<DiffData, String>,
    },
    WorktreeDiff {
        rev: String,
        result: Result<Vec<FileChange>, String>,
    },
    CompareCommits(Result<Vec<Commit>, String>),
    Status(Result<(Vec<StatusEntry>, RepoState), String>),
    /// Workspace overview numbers, loaded with the status.
    Overview(Overview),
    Stashes(Result<Vec<Stash>, String>),
    StashDetails {
        hash: String,
        result: Result<CommitDetails, String>,
    },
    LastMessage(String),
    Conflict {
        path: String,
        result: Result<(ConflictFile, MergeContext), String>,
    },
    /// Conflicts dialog contents: description and unmerged files.
    ConflictInfo(Result<(MergeContext, Vec<UnmergedPath>), String>),
    Progress(String),
    /// Verbose output lines (git commands and batch markers).
    GitTrace(Vec<TraceLine>),
    OpDone {
        op: Op,
        result: Result<String, String>,
    },
    FsChanged,
}

#[derive(Clone)]
pub struct Jobs {
    pub git: Git,
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Jobs {
    pub fn new(git: Git, tx: Sender<Msg>, ctx: egui::Context) -> Self {
        Jobs { git, tx, ctx }
    }

    fn spawn(&self, f: impl FnOnce(&Git, &Sender<Msg>) + Send + 'static) {
        let git = self.git.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            f(&git, &tx);
            ctx.request_repaint();
        });
    }

    pub fn load_log(&self, generation: u64, split: bool, filter: LogFilter) {
        self.spawn(move |git, tx| {
            let result = build_log(git, &filter).map(Box::new).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Log { generation, split, result });
        });
    }

    pub fn load_details(&self, hash: String) {
        self.spawn(move |git, tx| {
            let result = git_core::log::read_details(git, &hash).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Details { hash, result });
        });
    }

    pub fn load_stash_details(&self, hash: String) {
        self.spawn(move |git, tx| {
            let result = git_core::log::read_details(git, &hash).map_err(|e| e.to_string());
            let _ = tx.send(Msg::StashDetails { hash, result });
        });
    }

    pub fn load_containing(&self, hash: String) {
        self.spawn(move |git, tx| {
            let result = git_core::log::containing_branches(git, &hash).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Containing { hash, result });
        });
    }

    pub fn load_diff(&self, request: DiffRequest) {
        self.spawn(move |git, tx| {
            let result = (|| -> git_core::Result<DiffData> {
                let old = content::read(git, &request.old, &request.old_path)?;
                let new = content::read(git, &request.new, &request.new_path)?;
                let context = if request.full { WHOLE_FILE } else { 3 };
                Ok(DiffData {
                    old_label: source_label(&request.old),
                    new_label: source_label(&request.new),
                    diff: content::diff(old.as_deref(), new.as_deref(), context),
                    old_bytes: old,
                    new_bytes: new,
                })
            })()
            .map_err(|e| e.to_string());
            let _ = tx.send(Msg::Diff { request, result });
        });
    }

    pub fn load_worktree_diff(&self, rev: String) {
        self.spawn(move |git, tx| {
            let result = git_core::log::read_worktree_changes(git, &rev).map_err(|e| e.to_string());
            let _ = tx.send(Msg::WorktreeDiff { rev, result });
        });
    }

    /// Recent commits of the checked out branch, for the compare dialog.
    pub fn load_compare_commits(&self) {
        self.spawn(|git, tx| {
            let filter = LogFilter { revisions: vec!["HEAD".into()], max_count: Some(COMPARE_COMMITS), ..Default::default() };
            let result = git_core::log::read_log(git, &filter).map_err(|e| e.to_string());
            let _ = tx.send(Msg::CompareCommits(result));
        });
    }

    pub fn load_status(&self) {
        self.spawn(|git, tx| {
            let result = git_core::status::read_status(git)
                .map(|s| (s, repo_state::read_state(git)))
                .map_err(|e| e.to_string());
            let _ = tx.send(Msg::Status(result));
            let _ = tx.send(Msg::Overview(Overview {
                stat: git_core::status::diff_shortstat(git).unwrap_or_default(),
                last_fetch: git_core::status::last_fetch_time(git),
            }));
        });
    }

    pub fn load_stashes(&self) {
        self.spawn(|git, tx| {
            let result = git_core::stash::list(git).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Stashes(result));
        });
    }

    pub fn load_last_message(&self) {
        self.spawn(|git, tx| {
            if let Ok(m) = git_core::ops::last_commit_message(git) {
                let _ = tx.send(Msg::LastMessage(m));
            }
        });
    }

    pub fn load_conflict(&self, path: String) {
        self.spawn(move |git, tx| {
            let result = git_core::conflicts::load(git, &path)
                .map(|f| {
                    let n = git_core::conflicts::list_unmerged(git).map(|u| u.len()).unwrap_or(1);
                    (f, git_core::merge_context::read(git, n))
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(Msg::Conflict { path, result });
        });
    }

    pub fn load_conflict_info(&self) {
        self.spawn(|git, tx| {
            let result = git_core::conflicts::list_unmerged(git)
                .map(|files| (git_core::merge_context::read(git, files.len()), files))
                .map_err(|e| e.to_string());
            let _ = tx.send(Msg::ConflictInfo(result));
        });
    }

    pub fn run_op(&self, op: Op) {
        self.spawn(move |git, tx| {
            let progress_tx = tx.clone();
            let mut progress = |line: &str| {
                let _ = progress_tx.send(Msg::Progress(line.to_string()));
            };
            let started = std::time::Instant::now();
            BATCH.with(|b| *b.borrow_mut() = Some(Vec::new()));
            let result = op.clone().run(git, &mut progress).map_err(|e| e.output());
            let cmds = BATCH.with(|b| b.borrow_mut().take()).unwrap_or_default();
            if !cmds.is_empty() {
                let mut lines = Vec::new();
                let multi = cmds.len() > 1;
                if multi {
                    lines.push(TraceLine::BatchBegin(op.title()));
                }
                lines.extend(cmds.into_iter().map(TraceLine::Command));
                if multi {
                    lines.push(TraceLine::BatchEnd { title: op.title(), ok: result.is_ok(), elapsed: started.elapsed() });
                }
                let _ = tx.send(Msg::GitTrace(lines));
            }
            let _ = tx.send(Msg::OpDone { op, result });
        });
    }
}

fn source_label(s: &Source) -> String {
    match s {
        Source::Empty => "(none)".into(),
        Source::Revision(r) if r.len() == 40 => r[..8].to_string(),
        Source::Revision(r) => r.clone(),
        Source::Index => "Staged".into(),
        Source::WorkTree => "Working tree".into(),
    }
}

fn build_log(git: &Git, filter: &LogFilter) -> git_core::Result<LogData> {
    let refs = refs::read_refs(git)?;
    let labels = refs.labels_by_commit();
    let unpushed = git_core::log::unpushed(git);
    let commits = git_core::log::read_log(git, filter)?;
    let truncated = filter.max_count.is_some_and(|m| commits.len() >= m);
    let index: HashMap<String, usize> = commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.hash.clone(), i))
        .collect();
    let parents = commits
        .iter()
        .map(|c| c.parents.iter().map(|p| index.get(p).copied()).collect())
        .collect();
    // Heads in branch-layout priority order (GitRefManager.GitBranchLayoutComparator).
    let mut heads: Vec<(u8, String, usize)> = commits
        .iter()
        .enumerate()
        .filter_map(|(row, c)| {
            let best = labels
                .get(&c.hash)?
                .iter()
                .min_by_key(|l| (refs::layout_priority(l), l.name.clone()))?;
            Some((refs::layout_priority(best), best.name.clone(), row))
        })
        .collect();
    heads.sort();
    let heads: Vec<(usize, String)> = heads.into_iter().map(|(_, n, r)| (r, n)).collect();
    let graph = Graph::build(parents, &heads);
    Ok(LogData {
        unpushed,
        refs,
        labels,
        commits,
        graph,
        index,
        truncated,
    })
}

/// Watches the `.git` directory and reports changes (debounced by the UI).
pub fn watch(git_dir: &std::path::Path, tx: Sender<Msg>, ctx: egui::Context) -> Option<notify::RecommendedWatcher> {
    use notify::Watcher;
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let relevant = event.paths.iter().any(|p| {
            let s = p.to_string_lossy();
            !s.contains("/objects/") && !s.ends_with(".lock") && !s.contains("/logs/")
        });
        if relevant {
            let _ = tx.send(Msg::FsChanged);
            ctx.request_repaint();
        }
    })
    .ok()?;
    watcher
        .watch(git_dir, notify::RecursiveMode::Recursive)
        .ok()?;
    Some(watcher)
}
