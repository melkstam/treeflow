use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Local};

#[derive(Debug, Clone)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub head_sha: String,
    pub is_main: bool,
    pub is_bare: bool,
    pub is_prunable: bool,
    /// Filesystem creation time (macOS) or modified time as fallback.
    pub created_at: Option<DateTime<Local>>,
    pub last_modified: Option<DateTime<Local>>,
    /// (ahead, behind) relative to upstream tracking branch.
    pub ahead_behind: Option<(usize, usize)>,
}

impl Worktree {
    /// Short display name: strips "refs/heads/" prefix if present.
    pub fn display_branch(&self) -> &str {
        self.branch
            .strip_prefix("refs/heads/")
            .unwrap_or(&self.branch)
    }

    /// Best available timestamp for ordering (created_at preferred).
    pub fn sort_time(&self) -> Option<DateTime<Local>> {
        self.created_at.or(self.last_modified)
    }
}

/// Load all worktrees for the repository rooted at `repo_root`.
pub async fn load_worktrees(repo_root: PathBuf) -> Result<Vec<Worktree>> {
    let output = tokio::process::Command::new("git")
        .args(["-C", repo_root.to_str().unwrap_or("."), "worktree", "list", "--porcelain"])
        .output()
        .await
        .context("failed to run git worktree list")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git worktree list failed: {}", stderr);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut worktrees = parse_porcelain(&stdout);

    for wt in &mut worktrees {
        let (created, modified) = get_times(&wt.path);
        wt.created_at = created;
        wt.last_modified = modified;
    }

    // Fetch ahead/behind for all worktrees concurrently.
    let mut set = tokio::task::JoinSet::new();
    for (i, wt) in worktrees.iter().enumerate() {
        let path = wt.path.clone();
        let branch = wt.branch.clone();
        set.spawn(async move { (i, get_ahead_behind(&path, &branch).await) });
    }
    let mut ab: std::collections::HashMap<usize, Option<(usize, usize)>> = Default::default();
    while let Some(Ok((i, result))) = set.join_next().await {
        ab.insert(i, result);
    }
    for (i, wt) in worktrees.iter_mut().enumerate() {
        wt.ahead_behind = ab.remove(&i).flatten();
    }

    // Sort: main always first, then by created_at descending (newest on top).
    let main = worktrees.iter().position(|w| w.is_main);
    let main_wt = main.map(|i| worktrees.remove(i));

    worktrees.sort_by(|a, b| {
        b.sort_time().cmp(&a.sort_time())
    });

    if let Some(m) = main_wt {
        worktrees.insert(0, m);
    }

    Ok(worktrees)
}

fn parse_porcelain(text: &str) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    let mut current: Option<WorktreeBuilder> = None;

    for line in text.lines() {
        if line.starts_with("worktree ") {
            if let Some(b) = current.take() {
                if let Some(wt) = b.build() {
                    worktrees.push(wt);
                }
            }
            current = Some(WorktreeBuilder {
                path: PathBuf::from(line["worktree ".len()..].trim()),
                ..Default::default()
            });
        } else if let Some(ref mut b) = current {
            if let Some(sha) = line.strip_prefix("HEAD ") {
                b.head_sha = sha.trim().to_string();
            } else if let Some(branch) = line.strip_prefix("branch ") {
                b.branch = branch.trim().to_string();
            } else if line == "bare" {
                b.is_bare = true;
            } else if line.starts_with("prunable") {
                b.is_prunable = true;
            }
        }
    }

    if let Some(b) = current {
        if let Some(wt) = b.build() {
            worktrees.push(wt);
        }
    }

    // Mark the first non-bare worktree as main.
    let main_idx = worktrees.iter().position(|w| !w.is_bare);
    if let Some(i) = main_idx {
        worktrees[i].is_main = true;
    }

    worktrees
}

#[derive(Default)]
struct WorktreeBuilder {
    path: PathBuf,
    head_sha: String,
    branch: String,
    is_bare: bool,
    is_prunable: bool,
}

impl WorktreeBuilder {
    fn build(self) -> Option<Worktree> {
        if self.path.as_os_str().is_empty() {
            return None;
        }
        Some(Worktree {
            path: self.path,
            head_sha: self.head_sha,
            branch: self.branch,
            is_main: false,
            is_bare: self.is_bare,
            is_prunable: self.is_prunable,
            created_at: None,
            last_modified: None,
            ahead_behind: None,
        })
    }
}

/// Returns (created_at, last_modified). On macOS `created()` is available;
/// on other platforms both fall back to `modified()`.
fn get_times(path: &PathBuf) -> (Option<DateTime<Local>>, Option<DateTime<Local>>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (None, None);
    };

    let modified = meta.modified().ok().map(DateTime::<Local>::from);

    // `created()` is only reliable on macOS / Windows; treat errors as None.
    let created = meta.created().ok().map(DateTime::<Local>::from);

    (created, modified)
}

async fn get_ahead_behind(path: &PathBuf, branch: &str) -> Option<(usize, usize)> {
    let short_branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    if short_branch.is_empty() {
        return None;
    }

    let output = tokio::process::Command::new("git")
        .args([
            "-C",
            path.to_str()?,
            "rev-list",
            "--left-right",
            "--count",
            &format!("{}...@{{upstream}}", short_branch),
        ])
        .output()
        .await
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let s = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = s.trim().split_whitespace().collect();
    if parts.len() == 2 {
        let ahead = parts[0].parse().ok()?;
        let behind = parts[1].parse().ok()?;
        Some((ahead, behind))
    } else {
        None
    }
}
