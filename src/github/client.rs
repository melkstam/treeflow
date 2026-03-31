use anyhow::Result;

use crate::config::GlobalConfig;

/// Build an Octocrab client. Token resolution order:
/// 1. `global_config.github_token`
/// 2. `GITHUB_TOKEN` environment variable
/// 3. `gh auth token` CLI
pub async fn build_client(global_config: &GlobalConfig) -> Result<octocrab::Octocrab> {
    if let Some(token) = resolve_token(global_config).await {
        Ok(octocrab::OctocrabBuilder::new()
            .personal_token(token)
            .build()?)
    } else {
        // No token: unauthenticated client (lower rate limits, still works for public repos)
        Ok(octocrab::OctocrabBuilder::new().build()?)
    }
}

pub async fn resolve_token(global_config: &GlobalConfig) -> Option<String> {
    // 1. Explicit config
    if let Some(t) = &global_config.github_token {
        if !t.is_empty() {
            return Some(t.clone());
        }
    }

    // 2. Environment variable
    if let Ok(t) = std::env::var("GITHUB_TOKEN") {
        if !t.is_empty() {
            return Some(t);
        }
    }

    // 3. gh CLI
    if let Ok(output) = tokio::process::Command::new("gh")
        .args(["auth", "token"])
        .output()
        .await
    {
        if output.status.success() {
            let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }

    None
}
