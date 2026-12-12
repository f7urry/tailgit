//! Working tree status. Port of git4idea's `GitIndexStatusUtil`
//! (`git status --porcelain -z`).

use crate::error::Result;
use crate::runner::Git;

/// One entry of `git status --porcelain`, with the raw XY codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    pub path: String,
    /// Original path for renames/copies.
    pub orig_path: Option<String>,
    /// Index (staged) status code `X`.
    pub index: char,
    /// Work tree status code `Y`.
    pub worktree: char,
}

impl StatusEntry {
    pub fn is_untracked(&self) -> bool {
        self.index == '?' && self.worktree == '?'
    }

    pub fn is_ignored(&self) -> bool {
        self.index == '!' && self.worktree == '!'
    }

    /// Unmerged XY codes: `DD AU UD UA DU AA UU`.
    pub fn is_conflicted(&self) -> bool {
        matches!(
            (self.index, self.worktree),
            ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U')
        )
    }

    pub fn is_staged(&self) -> bool {
        !self.is_conflicted() && !matches!(self.index, ' ' | '?' | '!')
    }

    pub fn is_unstaged(&self) -> bool {
        !self.is_conflicted() && !matches!(self.worktree, ' ' | '?' | '!')
    }

    /// Human readable description of a conflict kind.
    pub fn conflict_description(&self) -> &'static str {
        match (self.index, self.worktree) {
            ('D', 'D') => "both deleted",
            ('A', 'U') => "added by us",
            ('U', 'D') => "deleted by them",
            ('U', 'A') => "added by them",
            ('D', 'U') => "deleted by us",
            ('A', 'A') => "both added",
            ('U', 'U') => "both modified",
            _ => "",
        }
    }
}

pub fn read_status(git: &Git) -> Result<Vec<StatusEntry>> {
    let text = git.read(&["status", "--porcelain", "-z", "--untracked-files=all"])?;
    Ok(parse_porcelain_z(&text))
}

/// Size of the uncommitted changes against HEAD (staged + unstaged, tracked files).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShortStat {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

/// `git diff HEAD --shortstat`; on an unborn branch, the staged changes only.
pub fn diff_shortstat(git: &Git) -> Result<ShortStat> {
    let text = match git.read(&["diff", "HEAD", "--shortstat"]) {
        Ok(t) => t,
        Err(_) => git.read(&["diff", "--cached", "--shortstat"])?,
    };
    Ok(parse_shortstat(&text))
}

/// Parses ` 3 files changed, 10 insertions(+), 2 deletions(-)`.
pub fn parse_shortstat(text: &str) -> ShortStat {
    let mut st = ShortStat::default();
    for part in text.trim().split(',') {
        let mut words = part.split_whitespace();
        let Some(n) = words.next().and_then(|n| n.parse::<u32>().ok()) else { continue };
        match words.next() {
            Some(w) if w.starts_with("file") => st.files = n,
            Some(w) if w.starts_with("insertion") => st.insertions = n,
            Some(w) if w.starts_with("deletion") => st.deletions = n,
            _ => {}
        }
    }
    st
}

/// When the remote refs were last fetched (`FETCH_HEAD` modification time), seconds since epoch.
pub fn last_fetch_time(git: &Git) -> Option<i64> {
    let meta = std::fs::metadata(git.git_dir().join("FETCH_HEAD")).ok()?;
    let t = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(t.as_secs() as i64)
}

/// Parses `git status --porcelain -z`. For renames and copies the entry is
/// `XY new\0old\0`.
pub fn parse_porcelain_z(text: &str) -> Vec<StatusEntry> {
    let mut entries = Vec::new();
    let mut parts = text.split('\0');
    while let Some(item) = parts.next() {
        if item.len() < 4 {
            continue;
        }
        let mut chars = item.chars();
        let x = chars.next().unwrap_or(' ');
        let y = chars.next().unwrap_or(' ');
        let path = item[3..].to_string();
        let orig_path = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            parts.next().map(str::to_string)
        } else {
            None
        };
        entries.push(StatusEntry {
            path,
            orig_path,
            index: x,
            worktree: y,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status() {
        let s = parse_porcelain_z("M  a.txt\0 M b.txt\0R  new.rs\0old.rs\0?? u.txt\0UU c.txt\0");
        assert_eq!(s.len(), 5);
        assert!(s[0].is_staged() && !s[0].is_unstaged());
        assert!(s[1].is_unstaged() && !s[1].is_staged());
        assert_eq!(s[2].orig_path.as_deref(), Some("old.rs"));
        assert!(s[3].is_untracked());
        assert!(s[4].is_conflicted() && !s[4].is_staged());
    }

    #[test]
    fn parses_shortstat() {
        let s = parse_shortstat(" 3 files changed, 10 insertions(+), 2 deletions(-)\n");
        assert_eq!(s, ShortStat { files: 3, insertions: 10, deletions: 2 });
        let s = parse_shortstat(" 1 file changed, 1 deletion(-)");
        assert_eq!(s, ShortStat { files: 1, insertions: 0, deletions: 1 });
        assert_eq!(parse_shortstat(""), ShortStat::default());
    }
}
