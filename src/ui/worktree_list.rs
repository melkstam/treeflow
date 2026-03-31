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
    let title = format!(" {} ", repo.repo_name);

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

    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Split inner area: optional search bar + list content
    let (search_area, list_area) = if repo.search_active {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(inner);
        (Some(parts[0]), parts[1])
    } else {
        (None, inner)
    };

    // Render search bar
    if let Some(search_rect) = search_area {
        let search_line = Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled("", Style::default().fg(Color::Cyan)),
            Span::raw("  "),
            Span::styled(
                format!("{}_", repo.search_query),
                Style::default().fg(Color::White).bold(),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(search_line).style(Style::default().bg(Color::Rgb(30, 34, 42))),
            search_rect,
        );
    }

    let items: Vec<ListItem> = repo
        .filtered_indices
        .iter()
        .enumerate()
        .map(|(display_i, &wt_i)| {
            let wt = &repo.worktrees[wt_i];
            build_list_item(app, repo, wt, display_i == repo.selected_index)
        })
        .collect();

    let mut list_state = ListState::default();
    list_state.select(Some(repo.selected_index));

    let list = List::new(items)
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(40, 44, 52))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(list, list_area, &mut list_state);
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

    // ── Line 1: [icon] [branch name]  [PR ref] ──────────────────────────────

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

    let pr_ref: String = if wt.is_main || is_loading {
        String::new()
    } else {
        match pr {
            Some(Some(info)) => match info.state {
                PrState::Open if info.is_draft => format!("#{} draft", info.number),
                PrState::Open => format!("#{}", info.number),
                PrState::Merged => format!("#{} merged", info.number),
                PrState::Closed => format!("#{} closed", info.number),
            },
            _ => String::new(),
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

    // ── Line 2: [CI] [reviews] [+add -del Nf] ───────────────────────────────

    let line2 = if wt.is_main {
        Line::from(Span::styled("   primary worktree", Style::default().fg(Color::DarkGray)))
    } else if is_loading {
        Line::from(vec![
            Span::raw("   "),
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

                let mut spans = vec![Span::raw("   ")];

                spans.push(Span::styled(
                    format!("CI {}  ", info.ci_status.symbol()),
                    Style::default().fg(ci_color),
                ));

                if info.change_requests > 0 {
                    spans.push(Span::styled(
                        format!("{} req  ", info.change_requests),
                        Style::default().fg(Color::Red),
                    ));
                } else {
                    spans.push(Span::styled(
                        format!("{} appr  ", info.approvals),
                        Style::default().fg(review_color),
                    ));
                }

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
                Line::from(Span::styled("   no pull request", Style::default().fg(Color::DarkGray)))
            }
            None => Line::from(Span::styled("   ─", Style::default().fg(Color::DarkGray))),
        }
    };

    // ── Line 3: [calendar icon] [relative date] ─────────────────────────────

    let line3 = {
        let date_str = wt
            .sort_time()
            .map(|t| format!("   󰃰  {}", format_relative_time(&t)))
            .unwrap_or_default();
        Line::from(Span::styled(date_str, Style::default().fg(Color::DarkGray)))
    };

    // ── Blank spacer ─────────────────────────────────────────────────────────

    use ratatui::text::Text;
    ListItem::new(Text::from(vec![line1, line2, line3, Line::raw("")]))
}

fn draw_detail(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" detail ");

    let Some(wt) = repo.selected_worktree() else {
        frame.render_widget(block, area);
        return;
    };

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let branch_short = wt.branch.strip_prefix("refs/heads/").unwrap_or(&wt.branch);
    let pr = repo.pr_cache.get(branch_short).and_then(|p| p.as_ref());
    let is_pr_loading = repo.pr_loading.contains(branch_short);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::raw(""));

    if wt.is_main {
        draw_main_detail(&mut lines, wt, inner.width);
    } else if is_pr_loading {
        draw_loading_detail(&mut lines, app, wt, inner.width);
    } else if let Some(pr) = pr {
        draw_pr_detail(&mut lines, wt, pr, inner.width);
    } else {
        draw_no_pr_detail(&mut lines, wt, inner.width);
    }

    // Push action hints to bottom
    let hint_line = {
        let mut spans = vec![];
        if pr.is_some() {
            spans.push(Span::styled("[o] Open PR  ", Style::default().fg(Color::DarkGray)));
        }
        spans.push(Span::styled("[z] Editor  ", Style::default().fg(Color::DarkGray)));
        spans.push(Span::styled("[t] Terminal", Style::default().fg(Color::DarkGray)));
        Line::from(spans)
    };

    let content_height = lines.len() as u16;
    if inner.height > content_height + 1 {
        let padding = (inner.height - content_height - 1) as usize;
        for _ in 0..padding {
            lines.push(Line::raw(""));
        }
    }
    lines.push(hint_line);

    let para = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(para, inner);
}

fn draw_main_detail(lines: &mut Vec<Line>, wt: &Worktree, width: u16) {
    let branch = wt.display_branch();
    let path_str = truncate_path(&wt.path, (width as usize).saturating_sub(4));

    lines.push(Line::from(vec![
        Span::styled("  󰘬 ", Style::default().fg(Color::Cyan)),
        Span::styled(branch.to_string(), Style::default().bold()),
    ]));
    lines.push(Line::from(Span::styled(
        format!("  {}", path_str),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        "  󰋚 Primary worktree",
        Style::default().fg(Color::DarkGray),
    )));

    if let Some(ab) = wt.ahead_behind {
        if ab.0 > 0 || ab.1 > 0 {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(
                    format!("↑{}", ab.0),
                    Style::default().fg(if ab.0 > 0 { Color::Yellow } else { Color::DarkGray }),
                ),
                Span::raw(" ahead  "),
                Span::styled(
                    format!("↓{}", ab.1),
                    Style::default().fg(if ab.1 > 0 { Color::Red } else { Color::DarkGray }),
                ),
                Span::raw(" behind"),
            ]));
        }
    }

    if let Some(t) = wt.sort_time() {
        lines.push(Line::from(Span::styled(
            format!("  󰃰  Modified {}", format_relative_time(&t)),
            Style::default().fg(Color::DarkGray),
        )));
    }
}

fn draw_loading_detail(lines: &mut Vec<Line>, app: &App, wt: &Worktree, _width: u16) {
    let branch = wt.display_branch();
    lines.push(Line::from(vec![
        Span::styled("  󰘬 ", Style::default().fg(Color::Cyan)),
        Span::styled(branch.to_string(), Style::default().bold()),
    ]));
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(SPINNER[app.spinner_frame], Style::default().fg(Color::DarkGray)),
        Span::styled(" Fetching PR…", Style::default().fg(Color::DarkGray)),
    ]));
}

fn draw_no_pr_detail(lines: &mut Vec<Line>, wt: &Worktree, width: u16) {
    let branch = wt.display_branch();
    let path_str = truncate_path(&wt.path, (width as usize).saturating_sub(4));

    lines.push(Line::from(vec![
        Span::styled("  󰘬 ", Style::default().fg(Color::Cyan)),
        Span::styled(branch.to_string(), Style::default().bold()),
    ]));
    lines.push(Line::from(Span::styled(
        format!("  {}", path_str),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::raw(""));

    if let Some(ab) = wt.ahead_behind {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("↑{}", ab.0),
                Style::default().fg(if ab.0 > 0 { Color::Yellow } else { Color::DarkGray }),
            ),
            Span::raw(" ahead  "),
            Span::styled(
                format!("↓{}", ab.1),
                Style::default().fg(if ab.1 > 0 { Color::Red } else { Color::DarkGray }),
            ),
            Span::raw(" behind upstream"),
        ]));
    }

    if let Some(t) = wt.sort_time() {
        lines.push(Line::from(Span::styled(
            format!("  󰃰  Modified {}", format_relative_time(&t)),
            Style::default().fg(Color::DarkGray),
        )));
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        "  No pull request",
        Style::default().fg(Color::DarkGray),
    )));
}

fn draw_pr_detail(lines: &mut Vec<Line>, wt: &Worktree, pr: &PrInfo, width: u16) {
    let w = width as usize;

    // ── Status pill + PR number ──────────────────────────────────────────────
    let (state_icon, state_label, state_color) = match (&pr.state, pr.is_draft) {
        (PrState::Open, true) => ("◐", "DRAFT", Color::DarkGray),
        (PrState::Open, false) => ("●", "OPEN", Color::Green),
        (PrState::Merged, _) => ("⌥", "MERGED", Color::Magenta),
        (PrState::Closed, _) => ("○", "CLOSED", Color::DarkGray),
    };

    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            format!("{} {}", state_icon, state_label),
            Style::default().fg(state_color).bold(),
        ),
        Span::raw("  "),
        Span::styled(
            format!("#{}", pr.number),
            Style::default().fg(Color::DarkGray),
        ),
    ]));

    lines.push(Line::raw(""));

    // ── Title (bold, wrapping handled by Paragraph) ──────────────────────────
    let title = truncate(&pr.title, w.saturating_sub(4));
    lines.push(Line::from(Span::styled(
        format!("  {}", title),
        Style::default().bold(),
    )));

    lines.push(Line::raw(""));
    lines.push(separator(w));
    lines.push(Line::raw(""));

    // ── Branch info ──────────────────────────────────────────────────────────
    let branch = wt.display_branch();
    lines.push(Line::from(vec![
        Span::styled("  󰘬 ", Style::default().fg(Color::Cyan)),
        Span::styled(branch.to_string(), Style::default().fg(Color::White)),
    ]));

    if let Some(t) = wt.sort_time() {
        lines.push(Line::from(Span::styled(
            format!("  󰃰  Modified {}", format_relative_time(&t)),
            Style::default().fg(Color::DarkGray),
        )));
    }

    if pr.ahead > 0 || pr.behind > 0 {
        lines.push(Line::from(vec![
            Span::raw("  "),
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
    }

    if let Some(ab) = wt.ahead_behind {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("↑{} local ahead", ab.0),
                Style::default().fg(if ab.0 > 0 { Color::Yellow } else { Color::DarkGray }),
            ),
            Span::raw("  "),
            Span::styled(
                format!("↓{} local behind", ab.1),
                Style::default().fg(if ab.1 > 0 { Color::Red } else { Color::DarkGray }),
            ),
        ]));
    }

    lines.push(Line::raw(""));
    lines.push(separator(w));
    lines.push(Line::raw(""));

    // ── CHANGES section ──────────────────────────────────────────────────────
    lines.push(section_header("CHANGES"));
    lines.push(Line::raw(""));

    if pr.additions > 0 || pr.deletions > 0 {
        let diff_bar = diff_bar(pr.additions, pr.deletions, w.saturating_sub(18));
        lines.push(diff_bar);
        lines.push(Line::from(Span::styled(
            format!("  {} file{} changed", pr.changed_files, if pr.changed_files == 1 { "" } else { "s" }),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        lines.push(Line::from(Span::styled("  No diff data", Style::default().fg(Color::DarkGray))));
    }

    lines.push(Line::raw(""));
    lines.push(separator(w));
    lines.push(Line::raw(""));

    // ── CHECKS section ───────────────────────────────────────────────────────
    lines.push(section_header("CHECKS"));
    lines.push(Line::raw(""));

    let (ci_icon, ci_label, ci_color) = match pr.ci_status {
        CiStatus::Passed => ("󰗠", "All checks passed", Color::Green),
        CiStatus::Failed => ("󰅙", "Checks failed", Color::Red),
        CiStatus::Running => ("󰔟", "Checks running", Color::Yellow),
        CiStatus::Pending => ("󰔟", "Checks pending", Color::Yellow),
        CiStatus::Unknown => ("─", "No check data", Color::DarkGray),
    };

    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{} {}", ci_icon, ci_label), Style::default().fg(ci_color)),
    ]));

    lines.push(Line::raw(""));
    lines.push(separator(w));
    lines.push(Line::raw(""));

    // ── REVIEWS section ──────────────────────────────────────────────────────
    lines.push(section_header("REVIEWS"));
    lines.push(Line::raw(""));

    if pr.change_requests > 0 {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("󰸞 {} change request{}", pr.change_requests, if pr.change_requests == 1 { "" } else { "s" }),
                Style::default().fg(Color::Red),
            ),
        ]));
    } else if pr.approvals > 0 {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("󰸞 {} approval{}", pr.approvals, if pr.approvals == 1 { "" } else { "s" }),
                Style::default().fg(Color::Green),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled("  󰸞 No reviews yet", Style::default().fg(Color::DarkGray))));
    }

    let updated = format_utc_relative(&pr.updated_at);
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!("  󰃰  Updated {}", updated),
        Style::default().fg(Color::DarkGray),
    )));

    lines.push(Line::raw(""));
    lines.push(separator(w));
}

// ── Widget helpers ────────────────────────────────────────────────────────────

fn separator(width: usize) -> Line<'static> {
    let line = "─".repeat(width.saturating_sub(2));
    Line::from(Span::styled(
        format!(" {}", line),
        Style::default().fg(Color::Rgb(60, 64, 72)),
    ))
}

fn section_header(title: &'static str) -> Line<'static> {
    Line::from(Span::styled(
        format!("  {}", title),
        Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD),
    ))
}

fn diff_bar(additions: u32, deletions: u32, bar_width: usize) -> Line<'static> {
    let total = (additions + deletions) as f64;
    let bar_w = bar_width.max(4);

    let (add_blocks, del_blocks) = if total == 0.0 {
        (0, 0)
    } else {
        let add_n = ((additions as f64 / total) * bar_w as f64).round() as usize;
        let del_n = bar_w - add_n;
        (add_n, del_n)
    };

    let add_bar: String = "█".repeat(add_blocks);
    let del_bar: String = "█".repeat(del_blocks);

    // Fixed-width labels keep the bar anchored regardless of digit count.
    let add_label = format!("{:<6}", format!("+{}", additions));
    let del_label = format!("{:>6}", format!("-{}", deletions));

    Line::from(vec![
        Span::raw("  "),
        Span::styled(add_label, Style::default().fg(Color::Green)),
        Span::styled(add_bar, Style::default().fg(Color::Green)),
        Span::styled(del_bar, Style::default().fg(Color::Red)),
        Span::styled(del_label, Style::default().fg(Color::Red)),
    ])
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
