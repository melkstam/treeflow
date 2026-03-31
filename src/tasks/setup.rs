use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tokio::sync::mpsc;

use crate::message::Message;

/// Create a new worktree at `path` on branch `branch`.
/// If `from_existing` is true, checks out an existing branch instead of creating one.
/// `base_branch` (only used when `!from_existing`) specifies the starting point; defaults to HEAD.
pub async fn create_worktree(
    repo_root: &Path,
    path: &Path,
    branch: &str,
    from_existing: bool,
    base_branch: Option<&str>,
) -> Result<()> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C").arg(repo_root).arg("worktree").arg("add");
    cmd.arg(path);

    if from_existing {
        cmd.arg(branch);
    } else {
        cmd.arg("-b").arg(branch);
        if let Some(base) = base_branch {
            cmd.arg(base);
        }
    }

    let output = cmd.output().await.context("failed to run git worktree add")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git worktree add failed: {}", stderr.trim());
    }

    Ok(())
}

/// Copy files matching `patterns` (globs relative to `src_root`) into `dst_root`.
pub async fn copy_files(src_root: &Path, dst_root: &Path, patterns: &[String]) -> Result<()> {
    for pattern in patterns {
        let full_pattern = src_root.join(pattern);
        let pattern_str = full_pattern.to_string_lossy();

        match glob::glob(&pattern_str) {
            Ok(paths) => {
                for entry in paths.flatten() {
                    if !entry.is_file() {
                        continue;
                    }
                    // Compute relative path from src_root
                    let rel = entry.strip_prefix(src_root).unwrap_or(&entry);
                    let dst = dst_root.join(rel);

                    if let Some(parent) = dst.parent() {
                        tokio::fs::create_dir_all(parent).await.ok();
                    }

                    if let Err(e) = tokio::fs::copy(&entry, &dst).await {
                        tracing::warn!("Failed to copy {:?} → {:?}: {}", entry, dst, e);
                    } else {
                        tracing::debug!("Copied {:?} → {:?}", entry, dst);
                    }
                }
            }
            Err(e) => {
                tracing::warn!("Invalid glob pattern '{}': {}", pattern, e);
            }
        }
    }
    Ok(())
}

/// Run a setup script in the new worktree directory.
pub async fn run_setup_script(
    worktree_path: PathBuf,
    script: String,
    tx: mpsc::Sender<Message>,
    repo_index: usize,
) {
    tokio::spawn(async move {
        tracing::info!("Running setup script in {:?}: {}", worktree_path, script);

        let result = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .current_dir(&worktree_path)
            .output()
            .await;

        match result {
            Ok(output) => {
                let success = output.status.success();
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                let combined = if stderr.is_empty() {
                    stdout
                } else {
                    format!("{}\n{}", stdout, stderr)
                };

                if !success {
                    tracing::error!("Setup script failed in {:?}: {}", worktree_path, combined);
                }

                let _ = tx
                    .send(Message::SetupScriptFinished {
                        repo_index,
                        worktree_path,
                        success,
                        output: combined,
                    })
                    .await;
            }
            Err(e) => {
                let _ = tx
                    .send(Message::SetupScriptFinished {
                        repo_index,
                        worktree_path,
                        success: false,
                        output: e.to_string(),
                    })
                    .await;
            }
        }
    });
}

/// Delete a worktree (and optionally its local branch).
pub async fn delete_worktree(
    repo_root: &Path,
    worktree_path: &Path,
    branch: Option<&str>,
) -> Result<()> {
    let output = tokio::process::Command::new("git")
        .args(["-C", repo_root.to_str().unwrap_or(".")])
        .args(["worktree", "remove", "--force"])
        .arg(worktree_path)
        .output()
        .await
        .context("failed to run git worktree remove")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git worktree remove failed: {}", stderr.trim());
    }

    if let Some(branch) = branch {
        let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        let del = tokio::process::Command::new("git")
            .args(["-C", repo_root.to_str().unwrap_or(".")])
            .args(["branch", "-d", short])
            .output()
            .await;

        if let Ok(out) = del {
            if !out.status.success() {
                tracing::warn!(
                    "Branch deletion failed for {}: {}",
                    short,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
        }
    }

    Ok(())
}
