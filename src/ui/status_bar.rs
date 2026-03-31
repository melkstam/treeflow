use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, Screen, StatusLevel};

const SPINNER: [&str; 4] = ["⠋", "⠙", "⠹", "⠸"];

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let screen = app.repo().map(|r| r.screen.clone()).unwrap_or(Screen::WorktreeList);

    // Status message overrides keybinding hints
    if let Some((msg, level, _)) = &app.status_message {
        let color = match level {
            StatusLevel::Info => Color::Green,
            StatusLevel::Warning => Color::Yellow,
            StatusLevel::Error => Color::Red,
        };
        let line = Line::from(Span::styled(msg.as_str(), Style::default().fg(color)));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    // Show spinner if any repo is loading
    let any_loading = app
        .repos
        .iter()
        .any(|r| r.load_state == crate::app::LoadState::Loading || !r.pr_loading.is_empty());

    let hint = match screen {
        Screen::WorktreeList => {
            let spinner = if any_loading {
                format!("{}  ", SPINNER[app.spinner_frame])
            } else {
                String::new()
            };
            format!(
                "{}[n] New  [d] Delete  [o] PR  [z] Editor  [t] Terminal  [/] Search  [r] Refresh  [Tab] Switch repo  [q] Quit",
                spinner
            )
        }
        Screen::CreateWorktree => {
            let repo = app.repo();
            match repo.map(|r| (&r.create_dialog.mode, &r.create_dialog.active_field, r.create_dialog.base_in_list)) {
                Some((crate::app::CreateMode::NewBranch, crate::app::CreateField::BranchName, _)) => {
                    "[Enter] Next field  [Tab] Existing mode  [Esc] Cancel".to_string()
                }
                Some((crate::app::CreateMode::NewBranch, crate::app::CreateField::BaseBranch, false)) => {
                    "[↓] Browse list  [Enter] Create  [Tab] Switch field  [Esc] Cancel".to_string()
                }
                Some((crate::app::CreateMode::NewBranch, crate::app::CreateField::BaseBranch, true)) => {
                    "[↑↓] Navigate  [Enter] Select+Create  [↑ at top] Back to input  [Esc] Cancel".to_string()
                }
                Some((crate::app::CreateMode::ExistingBranch, _, _)) => {
                    "[Enter] Create  [Tab] New mode  [↑↓] Navigate  [Esc] Cancel".to_string()
                }
                None => "[Esc] Cancel".to_string(),
            }
        }
        Screen::ConfirmDelete(_) => {
            "[Enter] Confirm delete  [b] Toggle delete branch  [Esc] Cancel".to_string()
        }
        Screen::RepoManager => {
            "[Esc] Back".to_string()
        }
    };

    let line = Line::from(Span::styled(
        hint,
        Style::default()
            .fg(Color::DarkGray)
            .add_modifier(Modifier::DIM),
    ));
    frame.render_widget(Paragraph::new(line), area);
}
