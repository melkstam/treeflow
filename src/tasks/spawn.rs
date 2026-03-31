use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::message::Message;

/// Spawn a task to load all worktrees for a repo.
pub fn spawn_load_worktrees(tx: mpsc::Sender<Message>, repo_index: usize, repo_root: PathBuf) {
    tokio::spawn(async move {
        match crate::git::worktree::load_worktrees(repo_root).await {
            Ok(worktrees) => {
                let _ = tx.send(Message::WorktreesLoaded { repo_index, worktrees }).await;
            }
            Err(e) => {
                tracing::error!("Failed to load worktrees for repo {}: {}", repo_index, e);
                let _ = tx
                    .send(Message::WorktreesLoadFailed {
                        repo_index,
                        error: e.to_string(),
                    })
                    .await;
            }
        }
    });
}

/// Spawn a task to fetch GitHub PR info for a branch.
pub fn spawn_github_fetch(
    tx: mpsc::Sender<Message>,
    client: Arc<octocrab::Octocrab>,
    repo_index: usize,
    owner: String,
    repo: String,
    branch: String,
) {
    tokio::spawn(async move {
        let start = std::time::Instant::now();
        match crate::github::pr::fetch_pr_for_branch(&client, &owner, &repo, &branch).await {
            Ok(pr) => {
                tracing::debug!(
                    "Fetched PR for {}/{} branch={} in {:?}",
                    owner,
                    repo,
                    branch,
                    start.elapsed()
                );
                let _ = tx
                    .send(Message::PrInfoLoaded {
                        repo_index,
                        branch,
                        pr,
                    })
                    .await;
            }
            Err(e) => {
                tracing::error!("PR fetch failed for branch {}: {}", branch, e);
                let _ = tx
                    .send(Message::PrInfoFailed {
                        repo_index,
                        branch,
                        error: e.to_string(),
                    })
                    .await;
            }
        }
    });
}

/// Spawn a task to load all local+remote branches for the create dialog.
pub fn spawn_load_branches(tx: mpsc::Sender<Message>, repo_index: usize, repo_root: PathBuf) {
    tokio::spawn(async move {
        let output = tokio::process::Command::new("git")
            .args([
                "-C",
                repo_root.to_str().unwrap_or("."),
                "branch",
                "-a",
                "--format=%(refname:short)",
                "--sort=-committerdate",
            ])
            .output()
            .await;

        let branches = match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut seen = std::collections::HashSet::new();
                text.lines()
                    .map(|l| l.trim().to_string())
                    .filter(|b| !b.is_empty() && !b.contains("HEAD") && seen.insert(b.clone()))
                    .collect()
            }
            _ => Vec::new(),
        };

        let _ = tx.send(Message::BranchesLoaded { repo_index, branches }).await;
    });
}

/// Spawn the auto-refresh background task for a single repo.
/// Sends `Message::RefreshGitHub { repo_index }` every `interval_secs` seconds.
pub fn spawn_auto_refresh(
    tx: mpsc::Sender<Message>,
    repo_index: usize,
    interval_secs: u64,
) {
    tokio::spawn(async move {
        let duration = std::time::Duration::from_secs(interval_secs);
        loop {
            tokio::time::sleep(duration).await;
            if tx.send(Message::RefreshGitHub { repo_index }).await.is_err() {
                break; // channel closed, app is shutting down
            }
        }
    });
}
