use std::path::PathBuf;

use crossterm::event::KeyEvent;

use crate::git::worktree::Worktree;
use crate::github::pr::PrInfo;

#[derive(Debug)]
pub enum Message {
    // Terminal events
    KeyEvent(KeyEvent),
    Resize(u16, u16),
    Tick,

    // Worktree data (tagged with repo_index to avoid cross-repo pollution)
    WorktreesLoaded {
        repo_index: usize,
        worktrees: Vec<Worktree>,
    },
    WorktreesLoadFailed {
        repo_index: usize,
        error: String,
    },

    // GitHub PR data
    PrInfoLoaded {
        repo_index: usize,
        branch: String,
        pr: Option<PrInfo>,
    },
    PrInfoFailed {
        repo_index: usize,
        branch: String,
        error: String,
    },

    // Worktree mutations
    WorktreeCreated {
        repo_index: usize,
        path: PathBuf,
    },
    WorktreeCreateFailed {
        repo_index: usize,
        error: String,
    },
    WorktreeDeleted {
        repo_index: usize,
        path: PathBuf,
    },
    WorktreeDeleteFailed {
        repo_index: usize,
        error: String,
    },
    SetupScriptFinished {
        repo_index: usize,
        worktree_path: PathBuf,
        success: bool,
        output: String,
    },

    // Refresh triggers
    RefreshGitHub {
        repo_index: usize,
    },
    RefreshAll {
        repo_index: usize,
    },

    // GitHub client ready (built asynchronously)
    GithubClientReady {
        repo_index: usize,
        client: std::sync::Arc<octocrab::Octocrab>,
    },

    // Multi-repo management
    SwitchRepo(usize),
    AddRepo(PathBuf),
    RemoveRepo(usize),

    Quit,
}
