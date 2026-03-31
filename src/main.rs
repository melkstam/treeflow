mod app;
mod config;
mod git;
mod github;
mod message;
mod tasks;
mod terminal;
mod ui;

use std::io;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{Event, EventStream};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;
use tokio::time::interval;

use app::App;
use message::Message;

#[tokio::main]
async fn main() -> Result<()> {
    setup_logging()?;

    // Discover the repo from cwd (best-effort; app handles the None case)
    let cwd_repo = git::repository::discover_current().ok();

    // Load global config (missing file is fine — defaults are used)
    let global_config = config::load_global().unwrap_or_default();

    // Build initial app state
    let mut app = App::new(global_config, cwd_repo);

    // Message channel: background tasks → main loop
    let (tx, mut rx) = mpsc::channel::<Message>(128);

    // Kick off worktree load for the initial active repo
    app.spawn_initial_loads(&tx);

    // Set up terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut event_stream = EventStream::new();
    let mut tick = interval(Duration::from_millis(250));

    loop {
        terminal.draw(|f| ui::draw(f, &app))?;

        let msg = tokio::select! {
            Some(Ok(event)) = event_stream.next() => {
                match event {
                    Event::Key(k) => Message::KeyEvent(k),
                    Event::Resize(w, h) => Message::Resize(w, h),
                    _ => continue,
                }
            }
            Some(msg) = rx.recv() => msg,
            _ = tick.tick() => Message::Tick,
        };

        app.update(msg, &tx);

        if !app.running {
            break;
        }
    }

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}

fn setup_logging() -> Result<()> {
    let log_dir = dirs::data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("treeflow");
    std::fs::create_dir_all(&log_dir)?;

    let file_appender = tracing_appender::rolling::daily(log_dir, "treeflow.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);

    // Keep _guard alive for the program lifetime by leaking it
    std::mem::forget(_guard);

    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    Ok(())
}
