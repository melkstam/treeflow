use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RepoConfig {
    /// Override worktree base dir for this repo.
    pub worktree_base_dir: Option<String>,

    /// SSH hostname for remote dev server (used when editor_ssh = true).
    pub ssh_host: Option<String>,

    /// Shell command run in new worktree after creation.
    pub setup_script: Option<String>,

    /// Additional files/globs to copy from main worktree on creation.
    pub copy_files: Vec<String>,

    /// Named scripts runnable from the TUI.
    pub scripts: HashMap<String, String>,
}
