use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, LoadState, RepoState};
use crate::git::worktree::Worktree;
use crate::github::pr::{CiStatus, PrInfo, PrState};

const SPINNER: [&str; 4] = ["⠋", "⠙", "⠹", "⠸"];

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(repo) = app.repo() else {
        let msg = Paragraph::new("No repositories configured.\nPress [A] to add a repository.")
            .block(Block::default().borders(Borders::ALL).title("treeflow"));
        frame.render_widget(msg, area);
        return;
    };

    // Wide mode: list (40%) + detail (60%)
    // Narrow mode (<100 cols): list only
    let wide = area.width >= 100;

    if wide {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
            .split(area);
        draw_list(frame, app, repo, chunks[0]);
        draw_detail(frame, app, repo, chunks[1]);
    } else {
        draw_list(frame, app, repo, area);
    }
}

fn draw_list(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let title = if repo.search_active {
        format!(" {} / {} ", repo.repo_name, repo.search_query)
    } else {
        format!(" {} ", repo.repo_name)
    };

    let items: Vec<ListItem> = repo
        .filtered_indices
        .iter()
        .enumerate()
        .map(|(display_i, &wt_i)| {
            let wt = &repo.worktrees[wt_i];
            build_list_item(app, repo, wt, display_i == repo.selected_index)
        })
        .collect();

    let loading_indicator = match &repo.load_state {
        LoadState::Loading => format!(" {} Loading…", SPINNER[app.spinner_frame]),
        LoadState::Failed(e) => format!(" ✗ {}", e),
        _ if repo.filtered_indices.is_empty() && repo.search_active => {
            " No matches".to_string()
        }
        _ if repo.filtered_indices.is_empty() => " No worktrees".to_string(),
        _ => String::new(),
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .title_style(Style::default().bold());

    if !loading_indicator.is_empty() && repo.worktrees.is_empty() {
        let msg = Paragraph::new(loading_indicator.trim()).block(block);
        frame.render_widget(msg, area);
        return;
    }

    let mut list_state = ListState::default();
    list_state.select(Some(repo.selected_index));

    let list = List::new(items)
        .block(block)
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(40, 44, 52))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(list, area, &mut list_state);
}

fn build_list_item(
    app: &App,
    repo: &RepoState,
    wt: &Worktree,
    _selected: bool,
) -> ListItem<'static> {
    let branch = wt.display_branch().to_string();
    let branch_short = wt.branch.strip_prefix("refs/heads/").unwrap_or(&wt.branch).to_string();

    let pr = repo.pr_cache.get(&branch_short);
    let is_loading = repo.pr_loading.contains(&branch_short);

    // ── Line 1: [icon] [branch name]  [PR ref / loading] ──────────────────

    let (pr_icon, pr_icon_color) = if wt.is_main {
        (" ", Color::DarkGray)
    } else if is_loading {
        (SPINNER[app.spinner_frame], Color::DarkGray)
    } else {
        match pr {
            Some(Some(info)) if info.state == PrState::Open && info.is_draft => ("◐", Color::DarkGray),
            Some(Some(info)) if info.state == PrState::Open => ("●", Color::Green),
            Some(Some(info)) if info.state == PrState::Merged => ("⌥", Color::Magenta),
            Some(Some(_)) => ("○", Color::DarkGray),
            _ => ("─", Color::DarkGray),
        }
    };

    let pr_ref: String = if wt.is_main {
        String::new()
    } else if is_loading {
        String::new()
    } else {
        match pr {
            Some(Some(info)) => {
                let label = match info.state {
                    PrState::Open if info.is_draft => format!("#{} draft", info.number),
                    PrState::Open => format!("#{}", info.number),
                    PrState::Merged => format!("#{} merged", info.number),
                    PrState::Closed => format!("#{} closed", info.number),
                };
                label
            }
            Some(None) => String::new(), // no PR
            None => String::new(),
        }
    };

    let pr_ref_color = match pr {
        Some(Some(info)) if info.state == PrState::Open && !info.is_draft => Color::Green,
        Some(Some(info)) if info.state == PrState::Merged => Color::Magenta,
        _ => Color::DarkGray,
    };

    let line1 = Line::from(vec![
        Span::styled(format!("{} ", pr_icon), Style::default().fg(pr_icon_color)),
        Span::styled(branch, Style::default().add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled(pr_ref, Style::default().fg(pr_ref_color)),
    ]);

    // ── Line 2: [CI] [reviews] [+add -del] [N files] ──────────────────────

    let line2 = if wt.is_main {
        Line::from(Span::styled("  main worktree", Style::default().fg(Color::DarkGray)))
    } else if is_loading {
        Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("{} fetching…", SPINNER[app.spinner_frame]),
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else {
        match pr {
            Some(Some(info)) => {
                let ci_color = match info.ci_status {
                    CiStatus::Passed => Color::Green,
                    CiStatus::Failed => Color::Red,
                    CiStatus::Running | CiStatus::Pending => Color::Yellow,
                    CiStatus::Unknown => Color::DarkGray,
                };
                let review_color = if info.approvals > 0 { Color::Green } else { Color::DarkGray };

                let mut spans = vec![Span::raw("  ")];

                // CI
                spans.push(Span::styled(
                    format!("CI:{} ", info.ci_status.symbol()),
                    Style::default().fg(ci_color),
                ));

                // Reviews
                if info.change_requests > 0 {
                    spans.push(Span::styled(
                        format!("✗{}  ", info.change_requests),
                        Style::default().fg(Color::Red),
                    ));
                } else {
                    spans.push(Span::styled(
                        format!("✓{}  ", info.approvals),
                        Style::default().fg(review_color),
                    ));
                }

                // Diff size
                if info.additions > 0 || info.deletions > 0 {
                    spans.push(Span::styled(
                        format!("+{}", info.additions),
                        Style::default().fg(Color::Green),
                    ));
                    spans.push(Span::styled(
                        format!(" -{}", info.deletions),
                        Style::default().fg(Color::Red),
                    ));
                    if info.changed_files > 0 {
                        spans.push(Span::styled(
                            format!("  {}f", info.changed_files),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                }

                Line::from(spans)
            }
            Some(None) => {
                // Cached as "no PR"
                Line::from(Span::styled("  no pull request", Style::default().fg(Color::DarkGray)))
            }
            None => {
                // Not yet fetched (shouldn't linger long)
                Line::from(Span::styled("  ─", Style::default().fg(Color::DarkGray)))
            }
        }
    };

    use ratatui::text::Text;
    ListItem::new(Text::from(vec![line1, line2]))
}

fn draw_detail(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Detail ");

    let Some(wt) = repo.selected_worktree() else {
        frame.render_widget(block, area);
        return;
    };

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let branch = wt.display_branch();
    let branch_short = wt.branch.strip_prefix("refs/heads/").unwrap_or(&wt.branch);
    let pr = repo.pr_cache.get(branch_short).and_then(|p| p.as_ref());
    let is_pr_loading = repo.pr_loading.contains(branch_short);

    let mut lines: Vec<Line> = Vec::new();

    // Branch + path
    lines.push(Line::from(vec![
        Span::styled("Branch: ", Style::default().fg(Color::DarkGray)),
        Span::styled(branch, Style::default().bold()),
    ]));

    let path_str = truncate_path(&wt.path, (inner.width as usize).saturating_sub(10));
    lines.push(Line::from(vec![
        Span::styled("Path:   ", Style::default().fg(Color::DarkGray)),
        Span::raw(path_str),
    ]));

    if let Some((ahead, behind)) = wt.ahead_behind {
        lines.push(Line::from(vec![
            Span::styled("Local:  ", Style::default().fg(Color::DarkGray)),
            Span::styled(format!("↑{} ahead", ahead), Style::default().fg(if ahead > 0 { Color::Yellow } else { Color::DarkGray })),
            Span::raw("  "),
            Span::styled(format!("↓{} behind", behind), Style::default().fg(if behind > 0 { Color::Red } else { Color::DarkGray })),
        ]));
    }

    if let Some(modified) = &wt.last_modified {
        lines.push(Line::from(vec![
            Span::styled("Modified: ", Style::default().fg(Color::DarkGray)),
            Span::raw(format_relative_time(modified)),
        ]));
    }

    lines.push(Line::raw(""));

    // PR section
    if wt.is_main {
        lines.push(Line::from(Span::styled("  (main worktree)", Style::default().fg(Color::DarkGray))));
    } else if is_pr_loading {
        lines.push(Line::from(vec![
            Span::styled(SPINNER[app.spinner_frame], Style::default().fg(Color::DarkGray)),
            Span::styled(" Fetching PR…", Style::default().fg(Color::DarkGray)),
        ]));
    } else if let Some(pr) = pr {
        draw_pr_lines(&mut lines, pr, inner.width);
    } else {
        lines.push(Line::from(Span::styled("No pull request", Style::default().fg(Color::DarkGray))));
    }

    // Action hints at bottom
    if inner.height > lines.len() as u16 + 2 {
        let gap = inner.height as usize - lines.len() - 1;
        for _ in 0..gap {
            lines.push(Line::raw(""));
        }
    }

    let mut hint_spans = vec![];
    if pr.is_some() {
        hint_spans.push(Span::styled("[o] PR  ", Style::default().fg(Color::DarkGray)));
    }
    hint_spans.push(Span::styled("[z] Editor  ", Style::default().fg(Color::DarkGray)));
    hint_spans.push(Span::styled("[t] Terminal", Style::default().fg(Color::DarkGray)));
    lines.push(Line::from(hint_spans));

    let para = Paragraph::new(lines).wrap(Wrap { trim: true });
    frame.render_widget(para, inner);
}

fn draw_pr_lines(lines: &mut Vec<Line>, pr: &PrInfo, width: u16) {
    let max_title = (width as usize).saturating_sub(12);

    // PR title + number
    lines.push(Line::from(vec![
        Span::styled(format!("PR #{}: ", pr.number), Style::default().fg(Color::DarkGray)),
        Span::styled(truncate(&pr.title, max_title), Style::default().bold()),
    ]));

    // State
    let (state_str, state_color) = match (&pr.state, pr.is_draft) {
        (PrState::Open, true) => ("Draft", Color::DarkGray),
        (PrState::Open, false) => ("Open", Color::Green),
        (PrState::Merged, _) => ("Merged", Color::Magenta),
        (PrState::Closed, _) => ("Closed", Color::Red),
    };
    lines.push(Line::from(vec![
        Span::styled("Status: ", Style::default().fg(Color::DarkGray)),
        Span::styled(state_str, Style::default().fg(state_color).bold()),
    ]));

    // CI + reviews
    let ci_color = match pr.ci_status {
        CiStatus::Passed => Color::Green,
        CiStatus::Failed => Color::Red,
        CiStatus::Running | CiStatus::Pending => Color::Yellow,
        CiStatus::Unknown => Color::DarkGray,
    };
    lines.push(Line::from(vec![
        Span::styled("CI: ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            format!("{} {:?}", pr.ci_status.symbol(), pr.ci_status),
            Style::default().fg(ci_color),
        ),
        Span::styled("   Reviews: ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            format!("✓{}", pr.approvals),
            Style::default().fg(if pr.approvals > 0 { Color::Green } else { Color::DarkGray }),
        ),
        if pr.change_requests > 0 {
            Span::styled(
                format!("  ✗{}", pr.change_requests),
                Style::default().fg(Color::Red),
            )
        } else {
            Span::raw("")
        },
    ]));

    // Diff stats
    lines.push(Line::from(vec![
        Span::styled(
            format!("+{}", pr.additions),
            Style::default().fg(Color::Green),
        ),
        Span::styled(
            format!(" -{}", pr.deletions),
            Style::default().fg(Color::Red),
        ),
        Span::styled(
            format!("  {} files", pr.changed_files),
            Style::default().fg(Color::DarkGray),
        ),
    ]));

    // Ahead/behind base
    lines.push(Line::from(vec![
        Span::styled(
            format!("↑{} ahead", pr.ahead),
            Style::default().fg(if pr.ahead > 0 { Color::Yellow } else { Color::DarkGray }),
        ),
        Span::raw("  "),
        Span::styled(
            format!("↓{} behind base", pr.behind),
            Style::default().fg(if pr.behind > 0 { Color::Red } else { Color::DarkGray }),
        ),
    ]));

    // Updated at
    let updated = format_utc_relative(&pr.updated_at);
    lines.push(Line::from(vec![
        Span::styled("Updated: ", Style::default().fg(Color::DarkGray)),
        Span::raw(updated),
    ]));
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max.saturating_sub(1)])
    }
}

fn truncate_path(path: &std::path::Path, max: usize) -> String {
    let s = path.to_string_lossy();
    // Replace home dir with ~
    let s = if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy();
        if s.starts_with(home_str.as_ref()) {
            format!("~{}", &s[home_str.len()..])
        } else {
            s.into_owned()
        }
    } else {
        s.into_owned()
    };

    if s.len() <= max {
        s
    } else {
        format!("…{}", &s[s.len().saturating_sub(max.saturating_sub(1))..])
    }
}

fn format_relative_time(dt: &chrono::DateTime<chrono::Local>) -> String {
    let now = chrono::Local::now();
    let diff = now.signed_duration_since(*dt);
    format_duration(diff.num_seconds())
}

fn format_utc_relative(dt: &chrono::DateTime<chrono::Utc>) -> String {
    let now = chrono::Utc::now();
    let diff = now.signed_duration_since(*dt);
    format_duration(diff.num_seconds())
}

fn format_duration(secs: i64) -> String {
    if secs < 0 {
        return "just now".to_string();
    }
    if secs < 60 {
        return format!("{}s ago", secs);
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{}m ago", mins);
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{}h ago", hours);
    }
    let days = hours / 24;
    format!("{}d ago", days)
}
