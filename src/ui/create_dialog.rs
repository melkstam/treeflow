use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

use crate::app::{App, CreateField, CreateMode, RepoState};
use crate::config;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(repo) = app.repo() else { return };

    let dialog_width = 60.min(area.width.saturating_sub(4));
    let dialog_height = 22.min(area.height.saturating_sub(4));

    let dialog_area = centered_rect(dialog_width, dialog_height, area);

    frame.render_widget(Clear, dialog_area);

    match repo.create_dialog.mode {
        CreateMode::NewBranch => draw_new_branch_form(frame, app, repo, dialog_area),
        CreateMode::ExistingBranch => draw_existing_branch_picker(frame, repo, dialog_area),
    }
}

// ── New Branch: single form ───────────────────────────────────────────────────

fn draw_new_branch_form(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Create Worktree ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Blue));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let branch_active = repo.create_dialog.active_field == CreateField::BranchName;
    let base_active = repo.create_dialog.active_field == CreateField::BaseBranch;
    let base_in_list = repo.create_dialog.base_in_list;

    let branch_name = &repo.create_dialog.new_branch_name;
    let base_search = &repo.create_dialog.base_branch_search;

    let worktree_dir = config::resolve_worktree_base_dir(
        &app.global_config,
        repo.repo_config.as_ref(),
        &repo.repo_root,
        &repo.repo_name,
    );
    let dir_name = branch_name.replace('/', "-");
    let worktree_path = worktree_dir.join(&dir_name);
    let path_display = home_shrink(&worktree_path.to_string_lossy());

    // Branch name field
    let branch_label_color = if branch_active { Color::White } else { Color::DarkGray };
    let branch_value = if branch_active {
        format!("  > {}_", branch_name)
    } else {
        format!("  > {}", branch_name)
    };
    let branch_value_style = if branch_active {
        Style::default().fg(Color::White).bold()
    } else {
        Style::default().fg(Color::DarkGray)
    };

    // Base branch field
    let base_label_color = if base_active { Color::White } else { Color::DarkGray };
    let base_value = if base_active && !base_in_list {
        format!("  > {}_", base_search)
    } else {
        let text = if base_search.is_empty() { "HEAD" } else { base_search.as_str() };
        format!("  > {}", text)
    };
    let base_value_style = if base_active && !base_in_list {
        Style::default().fg(Color::White).bold()
    } else if base_active {
        Style::default().fg(Color::DarkGray)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let loading_hint = if repo.branches_loading {
        Span::styled("  loading…", Style::default().fg(Color::DarkGray))
    } else {
        Span::raw("")
    };

    // How many rows to allocate to the branch suggestion list
    let has_list = base_active;
    let max_list_rows = if has_list { 5u16 } else { 0u16 };

    // Fixed header rows: padding(1) + field1 label(1) + field1 input(1) + gap(1)
    //                   + field2 label(1) + field2 input(1)
    let header_rows = 6u16;
    // Separator + list + gap + path label + path value + separator + hint = fixed 7 rows (list varies)
    let footer_rows = 6u16;

    // Layout: [header][list area][footer]
    let list_rows = if has_list {
        inner.height.saturating_sub(header_rows + footer_rows).min(max_list_rows).max(2)
    } else {
        0
    };

    let constraints = if has_list {
        vec![
            Constraint::Length(header_rows),
            Constraint::Length(list_rows),
            Constraint::Length(footer_rows),
        ]
    } else {
        vec![
            Constraint::Length(header_rows),
            Constraint::Min(0),
            Constraint::Length(footer_rows),
        ]
    };

    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    let header_area = parts[0];
    let list_area = parts[1];
    let footer_area = parts[2];

    // ── Header (branch + base fields) ──────────────────────────────────────
    let header_lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Branch name", Style::default().fg(branch_label_color)),
            if branch_active {
                Span::styled("  [active]", Style::default().fg(Color::Blue).add_modifier(Modifier::DIM))
            } else {
                Span::raw("")
            },
        ]),
        Line::from(Span::styled(branch_value, branch_value_style)),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Base branch", Style::default().fg(base_label_color)),
            if base_active && !base_in_list {
                Span::styled("  [active]", Style::default().fg(Color::Blue).add_modifier(Modifier::DIM))
            } else {
                Span::raw("")
            },
            loading_hint,
        ]),
        Line::from(Span::styled(base_value, base_value_style)),
    ];
    frame.render_widget(Paragraph::new(header_lines), header_area);

    // ── Branch suggestion list ───────────────────────────────────────────
    if has_list {
        let filtered = repo.create_dialog.filtered_branches(&repo.available_branches);

        // Separator row + list rows
        let sep_list = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(list_area);

        let sep = Paragraph::new(Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            Style::default().fg(Color::Rgb(60, 64, 72)),
        )));
        frame.render_widget(sep, sep_list[0]);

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
        if base_in_list && !filtered.is_empty() {
            list_state.select(Some(
                repo.create_dialog.base_branch_index.min(items.len() - 1),
            ));
        }

        let list_style = if base_in_list {
            Style::default().bg(Color::Rgb(40, 44, 52)).bold()
        } else {
            Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM)
        };

        let list = List::new(items)
            .highlight_style(list_style)
            .highlight_symbol("▶ ");

        frame.render_stateful_widget(list, sep_list[1], &mut list_state);
    }

    // ── Footer (path + hint) ─────────────────────────────────────────────
    let max_path = inner.width as usize;
    let footer_lines = vec![
        Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            Style::default().fg(Color::Rgb(60, 64, 72)),
        )),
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
            "  [Tab] Switch  [Enter] Next/Create  [Esc] Cancel",
            Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM),
        )),
    ];
    frame.render_widget(Paragraph::new(footer_lines), footer_area);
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
