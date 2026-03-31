use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::App;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let mut spans: Vec<Span> = vec![
        Span::styled(
            "treeflow  ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    // Repo tabs
    for (i, repo) in app.repos.iter().enumerate() {
        let is_active = i == app.active_repo;
        let label = format!(" {} ", repo.repo_name);

        if is_active {
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                label,
                Style::default().fg(Color::DarkGray),
            ));
        }
        spans.push(Span::raw(" "));
    }

    // [+] add repo hint
    spans.push(Span::styled("[A] add  ", Style::default().fg(Color::DarkGray)));

    // Right-aligned hints — just append them; full right-alignment needs more layout work
    spans.push(Span::styled("[/] search  [?] help", Style::default().fg(Color::DarkGray)));

    let line = Line::from(spans);
    frame.render_widget(Paragraph::new(line), area);
}
