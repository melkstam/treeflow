use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::app::{App, RepoState};
use crate::config;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(repo) = app.repo() else { return };

    let dialog_width = 56.min(area.width.saturating_sub(4));
    let dialog_height = 12;

    let dialog_area = centered_rect(dialog_width, dialog_height, area);

    frame.render_widget(Clear, dialog_area);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Create Worktree ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Blue));

    let inner = block.inner(dialog_area);
    frame.render_widget(block, dialog_area);

    draw_create_content(frame, app, repo, inner);
}

fn draw_create_content(frame: &mut Frame, app: &App, repo: &RepoState, area: Rect) {
    let branch = &repo.create_branch_name;
    let cursor_branch = format!("{}_", branch); // show cursor

    // Derived worktree path
    let worktree_dir = config::resolve_worktree_base_dir(
        &app.global_config,
        repo.repo_config.as_ref(),
        &repo.repo_root,
        &repo.repo_name,
    );
    let dir_name = branch.replace('/', "-");
    let worktree_path = worktree_dir.join(&dir_name);
    let path_display = {
        let s = worktree_path.to_string_lossy().to_string();
        let home = dirs::home_dir()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_default();
        if s.starts_with(&home) {
            format!("~{}", &s[home.len()..])
        } else {
            s
        }
    };

    let checkbox_new = if !repo.create_from_existing { "[x]" } else { "[ ]" };
    let checkbox_existing = if repo.create_from_existing { "[x]" } else { "[ ]" };

    let max_path = area.width as usize;

    let lines = vec![
        Line::from(Span::styled("Branch name:", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(
            format!("  {}", cursor_branch),
            Style::default().fg(Color::White).bold(),
        )),
        Line::raw(""),
        Line::from(vec![
            Span::styled(checkbox_new, Style::default().fg(Color::Cyan)),
            Span::raw(" Create new branch"),
        ]),
        Line::from(vec![
            Span::styled(checkbox_existing, Style::default().fg(Color::Cyan)),
            Span::raw(" Checkout existing branch"),
        ]),
        Line::raw(""),
        Line::from(Span::styled("Directory:", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(
            format!("  {}", truncate_start(&path_display, max_path.saturating_sub(2))),
            Style::default().fg(Color::DarkGray),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            "[Enter] Create   [Space] Toggle   [Esc] Cancel",
            Style::default().fg(Color::DarkGray).add_modifier(Modifier::DIM),
        )),
    ];

    let para = Paragraph::new(lines).alignment(Alignment::Left);
    frame.render_widget(para, area);
}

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
