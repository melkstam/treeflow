mod confirm_dialog;
mod create_dialog;
mod header;
mod status_bar;
mod worktree_list;

use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::Frame;

use crate::app::{App, Screen};

/// Main draw entry point — called every frame.
pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // Outer layout: header (1 line) | content | status bar (1 line)
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);

    header::draw(frame, app, chunks[0]);
    status_bar::draw(frame, app, chunks[2]);

    // Main content area — always draw the list/detail as background
    worktree_list::draw(frame, app, chunks[1]);

    // Overlay dialogs
    let screen = app.repo().map(|r| r.screen.clone()).unwrap_or(Screen::WorktreeList);
    match screen {
        Screen::WorktreeList => {}
        Screen::CreateWorktree => {
            create_dialog::draw(frame, app, chunks[1]);
        }
        Screen::ConfirmDelete(idx) => {
            confirm_dialog::draw(frame, app, chunks[1], idx);
        }
        Screen::RepoManager => {
            draw_repo_manager(frame, app, chunks[1]);
        }
    }
}

fn draw_repo_manager(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    use ratatui::style::{Color, Style, Stylize};
    use ratatui::text::{Line, Span};
    use ratatui::widgets::{Block, Borders, Clear, List, ListItem};

    let dialog_width = 60.min(area.width.saturating_sub(4));
    let dialog_height = (app.repos.len() as u16 + 6).min(area.height.saturating_sub(4));

    let x = area.x + (area.width.saturating_sub(dialog_width)) / 2;
    let y = area.y + (area.height.saturating_sub(dialog_height)) / 2;
    let dialog_area = ratatui::layout::Rect { x, y, width: dialog_width, height: dialog_height };

    frame.render_widget(Clear, dialog_area);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Repositories ")
        .title_style(Style::default().bold())
        .border_style(Style::default().fg(Color::Cyan));

    let inner = block.inner(dialog_area);
    frame.render_widget(block, dialog_area);

    let mut items: Vec<ListItem> = app
        .repos
        .iter()
        .enumerate()
        .map(|(i, repo)| {
            let marker = if i == app.active_repo { "▶ " } else { "  " };
            let path = repo.repo_root.to_string_lossy();
            let home = dirs::home_dir()
                .map(|h| h.to_string_lossy().to_string())
                .unwrap_or_default();
            let path = if path.starts_with(&home) {
                format!("~{}", &path[home.len()..])
            } else {
                path.to_string()
            };
            let line = Line::from(vec![
                Span::raw(marker),
                Span::styled(&repo.repo_name, Style::default().bold()),
                Span::styled(format!("  {}", path), Style::default().fg(Color::DarkGray)),
            ]);
            ListItem::new(line)
        })
        .collect();

    items.push(ListItem::new(Line::raw("")));
    items.push(ListItem::new(Line::from(Span::styled(
        "[X] Remove current repo   [Esc] Close",
        Style::default().fg(Color::DarkGray),
    ))));

    let list = List::new(items);
    frame.render_widget(list, inner);
}
