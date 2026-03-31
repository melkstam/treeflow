use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::app::App;

pub fn draw(frame: &mut Frame, app: &App, area: Rect, wt_index: usize) {
    let Some(repo) = app.repo() else { return };
    let Some(wt) = repo.worktrees.get(wt_index) else { return };

    let dialog_width = 50.min(area.width.saturating_sub(4));
    let dialog_height = 10;

    let dialog_area = centered_rect(dialog_width, dialog_height, area);
    frame.render_widget(Clear, dialog_area);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Delete Worktree ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Red));

    let inner = block.inner(dialog_area);
    frame.render_widget(block, dialog_area);

    let branch = wt.display_branch();
    let path_str = {
        let s = wt.path.to_string_lossy().to_string();
        let home = dirs::home_dir()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_default();
        if s.starts_with(&home) {
            format!("~{}", &s[home.len()..])
        } else {
            s
        }
    };

    let checkbox = if repo.delete_also_branch { "[x]" } else { "[ ]" };

    let lines = vec![
        Line::from(Span::styled(branch, Style::default().bold().fg(Color::Yellow))),
        Line::from(Span::styled(
            truncate(&path_str, inner.width as usize),
            Style::default().fg(Color::DarkGray),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            "This will remove the worktree directory.",
            Style::default().fg(Color::White),
        )),
        Line::raw(""),
        Line::from(vec![
            Span::styled(checkbox, Style::default().fg(Color::Cyan)),
            Span::raw(" Also delete local branch [b]"),
        ]),
        Line::raw(""),
        Line::from(Span::styled(
            "[Enter] Confirm   [Esc] Cancel",
            Style::default()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::DIM),
        )),
    ];

    let para = Paragraph::new(lines).alignment(Alignment::Left);
    frame.render_widget(para, inner);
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

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("…{}", &s[s.len().saturating_sub(max.saturating_sub(1))..])
    }
}
