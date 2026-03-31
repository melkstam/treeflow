use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrInfo {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: PrState,
    pub is_draft: bool,
    pub approvals: u32,
    pub change_requests: u32,
    pub ci_status: CiStatus,
    /// Commits the PR branch is ahead of the base branch.
    pub ahead: u32,
    /// Commits the PR branch is behind the base branch.
    pub behind: u32,
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    pub updated_at: DateTime<Utc>,
    /// When this info was last fetched (for "updated Xm ago" display).
    #[serde(skip)]
    pub fetched_at: Option<std::time::Instant>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CiStatus {
    Unknown,
    Pending,
    Running,
    Passed,
    Failed,
}

impl CiStatus {
    pub fn symbol(&self) -> &'static str {
        match self {
            CiStatus::Unknown => "─",
            CiStatus::Pending => "·",
            CiStatus::Running => "…",
            CiStatus::Passed => "✓",
            CiStatus::Failed => "✗",
        }
    }
}

/// Fetch all PR data for a branch, making sub-requests concurrently.
pub async fn fetch_pr_for_branch(
    client: &octocrab::Octocrab,
    owner: &str,
    repo: &str,
    branch: &str,
) -> anyhow::Result<Option<PrInfo>> {
    use octocrab::params;

    // Find the PR for this branch
    let prs = client
        .pulls(owner, repo)
        .list()
        .head(format!("{}:{}", owner, branch))
        .state(params::State::Open)
        .per_page(1)
        .send()
        .await?;

    // Also check closed/merged PRs if no open one found
    let pr_stub = if let Some(pr) = prs.items.into_iter().next() {
        pr
    } else {
        let closed = client
            .pulls(owner, repo)
            .list()
            .head(format!("{}:{}", owner, branch))
            .state(params::State::Closed)
            .per_page(1)
            .send()
            .await?;
        match closed.items.into_iter().next() {
            Some(pr) => pr,
            None => return Ok(None),
        }
    };

    let pr_number = pr_stub.number;
    let base_branch = pr_stub
        .base
        .ref_field
        .clone();

    // Bind handlers to avoid temporaries being dropped inside join!
    let pulls_detail = client.pulls(owner, repo);
    let pulls_reviews = client.pulls(owner, repo);

    // Fetch full PR detail, reviews, and check runs concurrently
    let (pr_detail, reviews, checks, compare) = tokio::join!(
        pulls_detail.get(pr_number),
        pulls_reviews.list_reviews(pr_number).send(),
        fetch_check_status(client, owner, repo, &pr_stub.head.sha),
        fetch_compare(client, owner, repo, &base_branch, &pr_stub.head.sha),
    );

    let pr = pr_detail?;
    let state = if pr.merged_at.is_some() {
        PrState::Merged
    } else {
        match &pr.state {
            Some(s) if matches!(s, octocrab::models::IssueState::Closed) => PrState::Closed,
            _ => PrState::Open,
        }
    };

    let (approvals, change_requests) = match reviews {
        Ok(page) => count_reviews(&page.items),
        Err(_) => (0, 0),
    };

    let ci_status = checks.unwrap_or(CiStatus::Unknown);
    let (ahead, behind) = compare.unwrap_or((0, 0));

    Ok(Some(PrInfo {
        number: pr_number,
        title: pr.title.unwrap_or_default(),
        url: pr.html_url.map(|u| u.to_string()).unwrap_or_default(),
        state,
        is_draft: pr.draft.unwrap_or(false),
        approvals,
        change_requests,
        ci_status,
        ahead,
        behind,
        additions: pr.additions.unwrap_or(0) as u32,
        deletions: pr.deletions.unwrap_or(0) as u32,
        changed_files: pr.changed_files.unwrap_or(0) as u32,
        updated_at: pr.updated_at.unwrap_or_else(Utc::now),
        fetched_at: Some(std::time::Instant::now()),
    }))
}

fn count_reviews(reviews: &[octocrab::models::pulls::Review]) -> (u32, u32) {
    use octocrab::models::pulls::ReviewState;
    use std::collections::HashMap;

    // Only count the latest review per user
    let mut latest: HashMap<u64, &ReviewState> = HashMap::new();
    for review in reviews {
        if let (Some(user), Some(state)) = (&review.user, &review.state) {
            latest.insert(user.id.0, state);
        }
    }
    let approvals = latest
        .values()
        .filter(|s| matches!(s, ReviewState::Approved))
        .count() as u32;
    let changes = latest
        .values()
        .filter(|s| matches!(s, ReviewState::ChangesRequested))
        .count() as u32;
    (approvals, changes)
}

async fn fetch_check_status(
    client: &octocrab::Octocrab,
    owner: &str,
    repo: &str,
    sha: &str,
) -> anyhow::Result<CiStatus> {
    // Use the combined status + check runs endpoint
    let route = format!("/repos/{}/{}/commits/{}/check-runs", owner, repo, sha);
    let response: serde_json::Value = client.get(&route, None::<&()>).await?;

    let runs = response["check_runs"].as_array().cloned().unwrap_or_default();
    if runs.is_empty() {
        // Fall back to commit status
        let status_route = format!("/repos/{}/{}/commits/{}/status", owner, repo, sha);
        let status: serde_json::Value = client.get(&status_route, None::<&()>).await?;
        return Ok(combined_state_to_ci(status["state"].as_str().unwrap_or("unknown")));
    }

    // Aggregate check run conclusions
    let mut any_running = false;
    let mut any_failed = false;
    let mut any_pending = false;

    for run in &runs {
        let status = run["status"].as_str().unwrap_or("completed");
        let conclusion = run["conclusion"].as_str().unwrap_or("neutral");

        if status != "completed" {
            any_running = true;
        } else {
            match conclusion {
                "failure" | "timed_out" | "cancelled" => any_failed = true,
                "action_required" => any_pending = true,
                _ => {}
            }
        }
    }

    Ok(if any_failed {
        CiStatus::Failed
    } else if any_running {
        CiStatus::Running
    } else if any_pending {
        CiStatus::Pending
    } else {
        CiStatus::Passed
    })
}

fn combined_state_to_ci(state: &str) -> CiStatus {
    match state {
        "success" => CiStatus::Passed,
        "failure" | "error" => CiStatus::Failed,
        "pending" => CiStatus::Pending,
        _ => CiStatus::Unknown,
    }
}

async fn fetch_compare(
    client: &octocrab::Octocrab,
    owner: &str,
    repo: &str,
    base: &str,
    head: &str,
) -> anyhow::Result<(u32, u32)> {
    let route = format!("/repos/{}/{}/compare/{}...{}", owner, repo, base, head);
    let response: serde_json::Value = client.get(&route, None::<&()>).await?;
    let ahead = response["ahead_by"].as_u64().unwrap_or(0) as u32;
    let behind = response["behind_by"].as_u64().unwrap_or(0) as u32;
    Ok((ahead, behind))
}
