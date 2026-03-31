use std::path::Path;

use anyhow::{bail, Result};

/// Open a new terminal window in `path` using the configured terminal emulator.
/// If `terminal` is None, auto-detect from $TERM_PROGRAM.
pub fn open_terminal(path: &Path, terminal: Option<&str>) -> Result<()> {
    let term = terminal
        .map(|s| s.to_string())
        .or_else(detect_terminal)
        .unwrap_or_else(|| "terminal".to_string());

    tracing::debug!("Opening terminal '{}' in {:?}", term, path);

    match term.as_str() {
        "ghostty" => {
            std::process::Command::new("open")
                .args([
                    "-na",
                    "Ghostty.app",
                    "--args",
                    &format!("--working-directory={}", path.display()),
                ])
                .spawn()?;
        }
        "iterm2" | "iterm" => {
            let script = format!(
                r#"tell application "iTerm2"
    create window with default profile
    tell current session of current window
        write text "cd {path} && clear"
    end tell
end tell"#,
                path = path.display()
            );
            std::process::Command::new("osascript")
                .args(["-e", &script])
                .spawn()?;
        }
        "terminal" => {
            let script = format!(
                r#"tell application "Terminal"
    do script "cd {} && clear"
    activate
end tell"#,
                path.display()
            );
            std::process::Command::new("osascript")
                .args(["-e", &script])
                .spawn()?;
        }
        "warp" => {
            std::process::Command::new("open")
                .args(["-na", "Warp.app"])
                .arg(path)
                .spawn()?;
        }
        "kitty" => {
            std::process::Command::new("kitty")
                .args(["--directory", path.to_str().unwrap_or(".")])
                .spawn()?;
        }
        "alacritty" => {
            std::process::Command::new("alacritty")
                .args(["--working-directory", path.to_str().unwrap_or(".")])
                .spawn()?;
        }
        other => bail!("Unknown terminal emulator: '{}'. Supported: ghostty, iterm2, terminal, warp, kitty, alacritty", other),
    }

    Ok(())
}

/// Open `path` in the configured editor/IDE.
/// If `ssh_host` is Some, opens via SSH remote link.
pub fn open_editor(path: &Path, editor: &str, ssh_host: Option<&str>) -> Result<()> {
    tracing::debug!("Opening editor '{}' in {:?} (ssh={:?})", editor, path, ssh_host);

    match editor {
        "zed" => {
            if let Some(host) = ssh_host {
                let url = format!("ssh://{}{}", host, path.display());
                std::process::Command::new("zed").arg(&url).spawn()?;
            } else {
                std::process::Command::new("zed").arg(path).spawn()?;
            }
        }
        "cursor" => {
            std::process::Command::new("cursor").arg(path).spawn()?;
        }
        "vscode" | "code" => {
            std::process::Command::new("code").arg(path).spawn()?;
        }
        "idea" | "intellij" => {
            std::process::Command::new("idea").arg(path).spawn()?;
        }
        other => bail!("Unknown editor: '{}'. Supported: zed, cursor, vscode, idea", other),
    }

    Ok(())
}

fn detect_terminal() -> Option<String> {
    let term_program = std::env::var("TERM_PROGRAM").ok()?;
    let mapped = match term_program.to_lowercase().as_str() {
        "ghostty" => "ghostty",
        "iterm.app" => "iterm2",
        "apple_terminal" => "terminal",
        "warpapp" | "warp" => "warp",
        "kitty" => "kitty",
        "alacritty" => "alacritty",
        _ => return None,
    };
    Some(mapped.to_string())
}
