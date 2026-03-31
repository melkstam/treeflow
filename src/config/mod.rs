pub mod global;
pub mod repo;

pub use global::GlobalConfig;
pub use repo::RepoConfig;

use std::path::Path;

use anyhow::Result;

pub fn load_global() -> Result<GlobalConfig> {
    let path = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("treeflow")
        .join("config.toml");

    if !path.exists() {
        return Ok(GlobalConfig::default());
    }

    let text = std::fs::read_to_string(&path)?;
    let config: GlobalConfig = toml::from_str(&text)?;
    Ok(config)
}

pub fn save_global(config: &GlobalConfig) -> Result<()> {
    let path = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("treeflow")
        .join("config.toml");

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let text = toml::to_string_pretty(config)?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Load per-repo config from `{repo_root}/treeflow.toml`, then merge
/// `{repo_root}/treeflow.local.toml` on top (local overrides).
pub fn load_repo(repo_root: &Path) -> Result<RepoConfig> {
    let base_path = repo_root.join("treeflow.toml");
    let local_path = repo_root.join("treeflow.local.toml");

    let mut config = if base_path.exists() {
        let text = std::fs::read_to_string(&base_path)?;
        toml::from_str::<RepoConfig>(&text)?
    } else {
        RepoConfig::default()
    };

    // Merge local overrides on top
    if local_path.exists() {
        let text = std::fs::read_to_string(&local_path)?;
        let local: RepoConfig = toml::from_str(&text)?;
        if local.worktree_base_dir.is_some() {
            config.worktree_base_dir = local.worktree_base_dir;
        }
        if local.ssh_host.is_some() {
            config.ssh_host = local.ssh_host;
        }
        if local.setup_script.is_some() {
            config.setup_script = local.setup_script;
        }
        if !local.copy_files.is_empty() {
            // local copy_files *replaces* base (not appends) for full override control
            config.copy_files = local.copy_files;
        }
        config.scripts.extend(local.scripts);
    }

    Ok(config)
}

/// Resolve the actual worktree base directory for a repo.
/// Priority: repo_config override → global_config → default (sibling dir).
pub fn resolve_worktree_base_dir(
    global: &GlobalConfig,
    repo_config: Option<&RepoConfig>,
    repo_root: &Path,
    repo_name: &str,
) -> std::path::PathBuf {
    let template = repo_config
        .and_then(|r| r.worktree_base_dir.as_deref())
        .or_else(|| {
            if global.worktree_base_dir.is_empty() {
                None
            } else {
                Some(global.worktree_base_dir.as_str())
            }
        });

    if let Some(tmpl) = template {
        let expanded = tmpl.replace("{repo}", repo_name);
        let expanded = if expanded.starts_with('~') {
            dirs::home_dir()
                .unwrap_or_default()
                .join(expanded.trim_start_matches("~/"))
        } else {
            std::path::PathBuf::from(expanded)
        };
        return expanded;
    }

    // Default: sibling directory named `{repo_name}-worktrees`
    repo_root
        .parent()
        .unwrap_or(repo_root)
        .join(format!("{}-worktrees", repo_name))
}

/// Merge copy_files from global and repo configs (deduplicated, repo appends to global).
pub fn merged_copy_files(global: &GlobalConfig, repo_config: Option<&RepoConfig>) -> Vec<String> {
    let mut files = global.copy_files.clone();
    if let Some(repo) = repo_config {
        for f in &repo.copy_files {
            if !files.contains(f) {
                files.push(f.clone());
            }
        }
    }
    files
}
