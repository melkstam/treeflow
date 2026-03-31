# treeflow

A terminal UI for managing Git worktrees across multiple repositories.

## Features

- Multi-repo tabs — switch between configured repositories
- Create and delete worktrees with an interactive dialog
- GitHub PR details: diff stats, CI checks, review status, ahead/behind base
- Opens worktrees in your terminal or editor

## Installation

```sh
cargo install --path .
```

## Configuration

Create `~/.config/treeflow/config.toml`:

```toml
[[repos]]
path = "/path/to/your/repo"
```

## Usage

```sh
treeflow
```

| Key | Action |
|-----|--------|
| `Tab` / `Shift+Tab` | Switch repos |
| `↑` / `↓` | Navigate worktrees |
| `n` | Create worktree |
| `d` | Delete worktree |
| `t` | Open terminal |
| `e` | Open editor |
| `q` | Quit |

## Built with

- [Ratatui](https://ratatui.rs) — terminal UI
- [Tokio](https://tokio.rs) — async runtime
- [octocrab](https://github.com/XAMPPRocky/octocrab) — GitHub API
