use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    /// Base directory for new worktrees. `{repo}` expands to the repo name.
    pub worktree_base_dir: String,

    /// Terminal emulator: ghostty | iterm2 | terminal | warp | kitty
    pub terminal: Option<String>,

    /// Editor/IDE: zed | cursor | vscode
    pub editor: String,

    /// If true, open editor via SSH link (requires ssh_host in repo config).
    pub editor_ssh: bool,

    /// GitHub personal access token. Falls back to GITHUB_TOKEN env, then `gh auth token`.
    pub github_token: Option<String>,

    /// Seconds between automatic GitHub data refreshes (per repo).
    pub github_refresh_interval_secs: u64,

    /// Files/globs to copy from the main worktree on new worktree creation.
    pub copy_files: Vec<String>,

    /// Registered repositories shown as tabs.
    pub repos: Vec<RepoEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RepoEntry {
    pub path: String,
    pub name: Option<String>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            worktree_base_dir: String::new(), // resolved at runtime if empty
            terminal: None,                   // auto-detected from $TERM_PROGRAM
            editor: "zed".into(),
            editor_ssh: false,
            github_token: None,
            github_refresh_interval_secs: 60,
            copy_files: vec![".env".into(), ".env.local".into()],
            repos: Vec::new(),
        }
    }
}
