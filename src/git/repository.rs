use std::path::PathBuf;

use anyhow::{Context, Result};

pub struct RepoInfo {
    pub root: PathBuf,
    pub name: String,
    pub github_remote: Option<(String, String)>, // (owner, repo)
}

/// Discover the git repository from the current working directory.
pub fn discover_current() -> Result<RepoInfo> {
    let cwd = std::env::current_dir().context("failed to get current directory")?;
    discover_from(&cwd)
}

/// Discover the git repository rooted at or containing `path`.
pub fn discover_from(path: &std::path::Path) -> Result<RepoInfo> {
    let repo = git2::Repository::discover(path).context("not inside a git repository")?;

    // For a linked worktree, workdir() still returns the worktree's path.
    // commondir() points to the shared .git — workdir of the main worktree
    // is one level up from commondir's parent in most layouts, but the
    // safest approach is to run `git rev-parse --show-toplevel` in the path.
    let root = get_repo_root(path)?;
    let name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repo")
        .to_string();

    let github_remote = repo
        .find_remote("origin")
        .ok()
        .and_then(|r| r.url().map(|u| u.to_string()))
        .and_then(|url| parse_github_remote(&url));

    Ok(RepoInfo {
        root,
        name,
        github_remote,
    })
}

fn get_repo_root(path: &std::path::Path) -> Result<PathBuf> {
    let output = std::process::Command::new("git")
        .args(["-C", path.to_str().unwrap_or("."), "rev-parse", "--show-toplevel"])
        .output()
        .context("failed to run git rev-parse")?;

    if output.status.success() {
        let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(PathBuf::from(s))
    } else {
        // Fallback: use git2 workdir
        let repo = git2::Repository::discover(path)?;
        repo.workdir()
            .map(|p| p.to_path_buf())
            .context("repository has no working directory")
    }
}

pub fn parse_github_remote(url: &str) -> Option<(String, String)> {
    // SSH: git@github.com:owner/repo.git
    if let Some(rest) = url.strip_prefix("git@github.com:") {
        let name = rest.trim_end_matches(".git");
        let (owner, repo) = name.split_once('/')?;
        return Some((owner.to_string(), repo.to_string()));
    }

    // HTTPS: https://github.com/owner/repo.git  or  https://github.com/owner/repo
    if let Some(idx) = url.find("github.com/") {
        let path = &url[idx + "github.com/".len()..];
        let name = path.trim_end_matches(".git");
        // Strip any trailing query string or fragment
        let name = name.split('?').next().unwrap_or(name);
        let name = name.split('#').next().unwrap_or(name);
        let (owner, repo) = name.split_once('/')?;
        return Some((owner.to_string(), repo.to_string()));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ssh_remote() {
        let (o, r) = parse_github_remote("git@github.com:octocat/hello-world.git").unwrap();
        assert_eq!(o, "octocat");
        assert_eq!(r, "hello-world");
    }

    #[test]
    fn parse_https_remote() {
        let (o, r) = parse_github_remote("https://github.com/octocat/hello-world.git").unwrap();
        assert_eq!(o, "octocat");
        assert_eq!(r, "hello-world");
    }

    #[test]
    fn parse_https_no_git_suffix() {
        let (o, r) = parse_github_remote("https://github.com/octocat/hello-world").unwrap();
        assert_eq!(o, "octocat");
        assert_eq!(r, "hello-world");
    }
}
