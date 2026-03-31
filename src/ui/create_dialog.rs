use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

use crate::app::{App, CreateMode, CreateStep, RepoState};
use crate::config;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(repo) = app.repo() else { return };

    let dialog_width = 60.min(area.width.saturating_sub(4));
    let dialog_height = 20.min(area.height.saturating_sub(4));

    let dialog_area = centered_rect(dialog_width, dialog_height, area);

    frame.render_widget(Clear, dialog_area);

    match (&repo.create_dialog.mode, &repo.create_dialog.step) {
        (CreateMode::NewBranch, CreateStep::Input) => {
            draw_new_branch_input(frame, app, repo, dialog_area)
        }
        (CreateMode::NewBranch, CreateStep::BaseBranchPicker) => {
            draw_base_branch_picker(frame, repo, dialog_area)
        }
        (CreateMode::ExistingBranch, _) => {
            draw_existing_branch_picker(frame, repo, dialog_area)
        }
    }
}

// ── New Branch — Step 1: Name input ──────────────────────────────────────────

fn draw_new_branch_input(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Create Worktree ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Blue));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let branch = &repo.create_dialog.new_branch_name;

    let worktree_dir = config::resolve_worktree_base_dir(
        &app.global_config,
        repo.repo_config.as_ref(),
        &repo.repo_root,
        &repo.repo_name,
    );
    let dir_name = branch.replace('/', "-");
    let worktree_path = worktree_dir.join(&dir_name);
    let path_display = home_shrink(&worktree_path.to_string_lossy());

    let base_label = repo
        .create_dialog
        .base_branch_selected
        .as_deref()
        .unwrap_or("HEAD");

    let max_path = inner.width as usize;

    let loading_hint = if repo.branches_loading {
        Span::styled(" loading branches…", Style::default().fg(Color::DarkGray))
    } else {
        Span::raw("")
    };

    let lines = vec![
        Line::raw(""),
        Line::from(Span::styled("  󰘬  New branch name", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(
            format!("  > {}_", branch),
            Style::default().fg(Color::White).bold(),
        )),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Base: ", Style::default().fg(Color::DarkGray)),
            Span::styled(base_label.to_string(), Style::default().fg(Color::Cyan)),
            Span::styled("  [Enter → pick base]", Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM)),
            loading_hint,
        ]),
        Line::raw(""),
        Line::from(Span::styled("  Directory:", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(
            format!("  {}", truncate_start(&path_display, max_path.saturating_sub(2))),
            Style::default().fg(Color::DarkGray),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            Style::default().fg(Color::Rgb(60, 64, 72)),
        )),
        Line::from(Span::styled(
            "  [Enter] Next  [Tab] Existing mode  [Esc] Cancel",
            Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM),
        )),
    ];

    let para = Paragraph::new(lines);
    frame.render_widget(para, inner);
}

// ── New Branch — Step 2: Base branch picker ───────────────────────────────────

fn draw_base_branch_picker(frame: &mut Frame, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Select Base Branch ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Blue));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Split: search row + list
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0), Constraint::Length(2)])
        .split(inner);

    let search_area = parts[0];
    let list_area = parts[1];
    let hint_area = parts[2];

    // Search bar
    let search_line = vec![
        Line::from(vec![
            Span::styled("  󰍉  ", Style::default().fg(Color::Cyan)),
            Span::styled(
                format!("{}_", repo.create_dialog.base_branch_search),
                Style::default().fg(Color::White).bold(),
            ),
        ]),
        Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            Style::default().fg(Color::Rgb(60, 64, 72)),
        )),
    ];
    frame.render_widget(Paragraph::new(search_line), search_area);

    // Filtered branch list
    let filtered = repo.create_dialog.filtered_branches(&repo.available_branches);
    let idx = repo.create_dialog.base_branch_index;

    let items: Vec<ListItem> = filtered
        .iter()
        .map(|b| ListItem::new(Line::from(format!("  {}", b))))
        .collect();

    let mut list_state = ListState::default();
    if !items.is_empty() {
        list_state.select(Some(idx.min(items.len() - 1)));
    }

    let list = List::new(items)
        .highlight_style(Style::default().bg(Color::Rgb(40, 44, 52)).bold())
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(list, list_area, &mut list_state);

    // Hint row
    let hint = Paragraph::new(Line::from(Span::styled(
        "  [Enter] Select  [↑↓] Navigate  [Esc] Back",
        Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM),
    )));
    frame.render_widget(hint, hint_area);
}

// ── Existing Branch picker ────────────────────────────────────────────────────

fn draw_existing_branch_picker(frame: &mut Frame, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Checkout Branch ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Blue));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0), Constraint::Length(2)])
        .split(inner);

    let search_area = parts[0];
    let list_area = parts[1];
    let hint_area = parts[2];

    // Search bar
    let search_line = vec![
        Line::from(vec![
            Span::styled("  󰍉  ", Style::default().fg(Color::Cyan)),
            Span::styled(
                format!("{}_", repo.create_dialog.branch_search),
                Style::default().fg(Color::White).bold(),
            ),
        ]),
        Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            Style::default().fg(Color::Rgb(60, 64, 72)),
        )),
    ];
    frame.render_widget(Paragraph::new(search_line), search_area);

    // Filtered branch list
    let filtered = repo.create_dialog.filtered_branches(&repo.available_branches);
    let idx = repo.create_dialog.branch_list_index;

    let items: Vec<ListItem> = if repo.branches_loading && filtered.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "  Loading branches…",
            Style::default().fg(Color::DarkGray),
        )))]
    } else if filtered.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "  No matching branches",
            Style::default().fg(Color::DarkGray),
        )))]
    } else {
        filtered
            .iter()
            .map(|b| ListItem::new(Line::from(format!("  {}", b))))
            .collect()
    };

    let mut list_state = ListState::default();
    if !repo.branches_loading && !filtered.is_empty() {
        list_state.select(Some(idx.min(items.len() - 1)));
    }

    let list = List::new(items)
        .highlight_style(Style::default().bg(Color::Rgb(40, 44, 52)).bold())
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(list, list_area, &mut list_state);

    // Hint row
    let hint = Paragraph::new(Line::from(Span::styled(
        "  [Enter] Create  [Tab] New mode  [↑↓] Navigate  [Esc] Cancel",
        Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM),
    )));
    frame.render_widget(hint, hint_area);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect {
        x,
        y,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

fn truncate_start(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("…{}", &s[s.len() - max.saturating_sub(1)..])
    }
}

fn home_shrink(s: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy();
        if s.starts_with(home_str.as_ref()) {
            return format!("~{}", &s[home_str.len()..]);
        }
    }
    s.to_string()
}
