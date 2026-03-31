use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

use crate::config::{self, GlobalConfig, RepoConfig};
use crate::git::repository::RepoInfo;
use crate::git::worktree::Worktree;
use crate::github::pr::PrInfo;
use crate::message::Message;
use crate::tasks::spawn;

// ── Screen ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    WorktreeList,
    CreateWorktree,
    ConfirmDelete(usize), // index into worktrees vec
    RepoManager,
}

// ── Create dialog state ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateMode {
    NewBranch,
    ExistingBranch,
}

/// Which input field is active in the new-branch form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateField {
    BranchName,
    BaseBranch,
}

#[derive(Debug, Clone)]
pub struct CreateDialogState {
    pub mode: CreateMode,
    pub active_field: CreateField,
    /// Whether ↑↓ cursor is inside the base-branch suggestion list (vs the text input).
    pub base_in_list: bool,
    // New branch mode
    pub new_branch_name: String,
    pub base_branch_search: String,
    pub base_branch_index: usize,
    pub base_branch_selected: Option<String>, // None = default (HEAD)
    // Existing branch mode
    pub branch_search: String,
    pub branch_list_index: usize,
}

impl Default for CreateDialogState {
    fn default() -> Self {
        Self {
            mode: CreateMode::NewBranch,
            active_field: CreateField::BranchName,
            base_in_list: false,
            new_branch_name: String::new(),
            base_branch_search: String::new(),
            base_branch_index: 0,
            base_branch_selected: None,
            branch_search: String::new(),
            branch_list_index: 0,
        }
    }
}

impl CreateDialogState {
    /// Returns filtered branches for the base-branch picker or existing-branch picker.
    pub fn filtered_branches<'a>(&self, branches: &'a [String]) -> Vec<&'a String> {
        let q = match &self.mode {
            CreateMode::NewBranch => self.base_branch_search.to_lowercase(),
            CreateMode::ExistingBranch => self.branch_search.to_lowercase(),
        };
        if q.is_empty() {
            branches.iter().collect()
        } else {
            branches.iter().filter(|b| b.to_lowercase().contains(&q)).collect()
        }
    }

    pub fn move_list_up(&mut self) {
        let idx = self.list_index_mut();
        if *idx > 0 {
            *idx -= 1;
        }
    }

    pub fn move_list_down(&mut self, max: usize) {
        let idx = self.list_index_mut();
        if max > 0 {
            *idx = (*idx + 1).min(max - 1);
        }
    }

    fn list_index_mut(&mut self) -> &mut usize {
        match &self.mode {
            CreateMode::NewBranch => &mut self.base_branch_index,
            CreateMode::ExistingBranch => &mut self.branch_list_index,
        }
    }

    pub fn active_search_mut(&mut self) -> &mut String {
        match (&self.mode, &self.active_field) {
            (CreateMode::NewBranch, CreateField::BranchName) => &mut self.new_branch_name,
            (CreateMode::NewBranch, CreateField::BaseBranch) => &mut self.base_branch_search,
            (CreateMode::ExistingBranch, _) => &mut self.branch_search,
        }
    }
}

// ── Load state ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadState {
    Idle,
    Loading,
    Loaded,
    Failed(String),
}

// ── Status bar ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusLevel {
    Info,
    Warning,
    Error,
}

// ── Per-repo state ────────────────────────────────────────────────────────────

pub struct RepoState {
    pub repo_root: PathBuf,
    pub repo_name: String,
    pub github_remote: Option<(String, String)>, // (owner, repo)
    pub repo_config: Option<RepoConfig>,

    pub worktrees: Vec<Worktree>,
    pub load_state: LoadState,

    /// Which worktree is selected (index into `filtered_indices`).
    pub selected_index: usize,

    // Search/filter
    pub search_query: String,
    pub search_active: bool,
    /// Indices into `worktrees` that pass the current filter.
    pub filtered_indices: Vec<usize>,

    // GitHub cache: branch name (short) → PrInfo
    pub pr_cache: HashMap<String, Option<PrInfo>>,
    /// Branches currently being fetched.
    pub pr_loading: HashSet<String>,
    /// Whether GitHub client has been initialized for this repo.
    pub github_client: Option<Arc<octocrab::Octocrab>>,
    pub github_available: bool, // false = no token, skip fetching

    // Dialog / screen state (per-repo so tab switching preserves them)
    pub screen: Screen,
    pub create_dialog: CreateDialogState,
    pub delete_also_branch: bool,

    // Branch list for create dialog (loaded on open)
    pub available_branches: Vec<String>,
    pub branches_loading: bool,
}

impl RepoState {
    pub fn new(info: RepoInfo, repo_config: Option<RepoConfig>) -> Self {
        Self {
            repo_root: info.root,
            repo_name: info.name,
            github_remote: info.github_remote,
            repo_config,
            worktrees: Vec::new(),
            load_state: LoadState::Idle,
            selected_index: 0,
            search_query: String::new(),
            search_active: false,
            filtered_indices: Vec::new(),
            pr_cache: HashMap::new(),
            pr_loading: HashSet::new(),
            github_client: None,
            github_available: true,
            screen: Screen::WorktreeList,
            create_dialog: CreateDialogState::default(),
            delete_also_branch: false,
            available_branches: Vec::new(),
            branches_loading: false,
        }
    }

    /// Returns the currently selected worktree, if any.
    pub fn selected_worktree(&self) -> Option<&Worktree> {
        let idx = self.filtered_indices.get(self.selected_index)?;
        self.worktrees.get(*idx)
    }

    /// Returns the currently selected worktree index in `self.worktrees`.
    pub fn selected_worktree_index(&self) -> Option<usize> {
        self.filtered_indices.get(self.selected_index).copied()
    }

    pub fn rebuild_filter(&mut self) {
        if self.search_query.is_empty() {
            self.filtered_indices = (0..self.worktrees.len()).collect();
        } else {
            let q = self.search_query.to_lowercase();
            self.filtered_indices = self
                .worktrees
                .iter()
                .enumerate()
                .filter(|(_, w)| w.display_branch().to_lowercase().contains(&q))
                .map(|(i, _)| i)
                .collect();
        }
        // Clamp selection
        if !self.filtered_indices.is_empty() {
            self.selected_index = self.selected_index.min(self.filtered_indices.len() - 1);
        } else {
            self.selected_index = 0;
        }
    }

    pub fn move_up(&mut self) {
        if self.selected_index > 0 {
            self.selected_index -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if !self.filtered_indices.is_empty() {
            self.selected_index = (self.selected_index + 1).min(self.filtered_indices.len() - 1);
        }
    }

    pub fn move_top(&mut self) {
        self.selected_index = 0;
    }

    pub fn move_bottom(&mut self) {
        if !self.filtered_indices.is_empty() {
            self.selected_index = self.filtered_indices.len() - 1;
        }
    }

    /// Short branch name for selected worktree's PR cache lookup.
    pub fn selected_branch_short(&self) -> Option<String> {
        let wt = self.selected_worktree()?;
        Some(
            wt.branch
                .strip_prefix("refs/heads/")
                .unwrap_or(&wt.branch)
                .to_string(),
        )
    }
}

// ── App ───────────────────────────────────────────────────────────────────────

pub struct App {
    pub running: bool,
    pub repos: Vec<RepoState>,
    pub active_repo: usize,
    pub global_config: GlobalConfig,
    pub terminal_size: (u16, u16),
    pub status_message: Option<(String, StatusLevel, Instant)>,
    pub spinner_frame: usize,
}

impl App {
    pub fn new(global_config: GlobalConfig, cwd_repo: Option<RepoInfo>) -> Self {
        let mut repos: Vec<RepoState> = Vec::new();

        // Add repos from global config
        for entry in &global_config.repos {
            let expanded = expand_tilde(&entry.path);
            let path = PathBuf::from(expanded);

            if let Ok(mut info) = crate::git::repository::discover_from(&path) {
                if let Some(name) = &entry.name {
                    info.name = name.clone();
                }
                let repo_config = config::load_repo(&info.root).ok();
                repos.push(RepoState::new(info, repo_config));
            }
        }

        // Auto-add cwd repo if not already listed
        if let Some(info) = cwd_repo {
            let already_listed = repos.iter().any(|r| r.repo_root == info.root);
            if !already_listed {
                let repo_config = config::load_repo(&info.root).ok();
                repos.push(RepoState::new(info, repo_config));
            }
        }

        // If still empty, create a placeholder so the UI doesn't crash
        // (user will see an error message)
        Self {
            running: true,
            repos,
            active_repo: 0,
            global_config,
            terminal_size: (80, 24),
            status_message: None,
            spinner_frame: 0,
        }
    }

    pub fn repo(&self) -> Option<&RepoState> {
        self.repos.get(self.active_repo)
    }

    pub fn repo_mut(&mut self) -> Option<&mut RepoState> {
        self.repos.get_mut(self.active_repo)
    }

    /// Kick off initial data loads for all repos (worktrees + GitHub setup).
    pub fn spawn_initial_loads(&mut self, tx: &mpsc::Sender<Message>) {
        for i in 0..self.repos.len() {
            self.start_loading_repo(i, tx);
        }
    }

    fn start_loading_repo(&mut self, repo_index: usize, tx: &mpsc::Sender<Message>) {
        let Some(repo) = self.repos.get_mut(repo_index) else {
            return;
        };
        if repo.load_state == LoadState::Loading {
            return;
        }
        repo.load_state = LoadState::Loading;
        let root = repo.repo_root.clone();
        spawn::spawn_load_worktrees(tx.clone(), repo_index, root);

        // Start auto-refresh timer for this repo
        spawn::spawn_auto_refresh(
            tx.clone(),
            repo_index,
            self.global_config.github_refresh_interval_secs,
        );
    }

    fn ensure_github_client(&self, repo_index: usize, tx: &mpsc::Sender<Message>) {
        // We can't do async here, so spawn a task to build the client
        // and send back a synthetic WorktreesLoaded to trigger PR fetches.
        // Instead: the client is built lazily when we first need it.
        // For now, spawn a quick task that resolves the token and builds the client.
        let global = self.global_config.clone();
        let tx = tx.clone();
        tokio::spawn(async move {
            match crate::github::client::build_client(&global).await {
                Ok(client) => {
                    // Signal app to store client and begin fetching
                    // We reuse RefreshGitHub to trigger fetches once client is ready
                    // Store client via a dedicated path in update()
                    let _ = tx
                        .send(Message::GithubClientReady {
                            repo_index,
                            client: Arc::new(client),
                        })
                        .await;
                }
                Err(e) => {
                    tracing::warn!("Failed to build GitHub client for repo {}: {}", repo_index, e);
                }
            }
        });
    }

    fn spawn_pr_fetches_for_repo(&mut self, repo_index: usize, tx: &mpsc::Sender<Message>) {
        let Some(repo) = self.repos.get(repo_index) else {
            return;
        };
        let Some(client) = repo.github_client.clone() else {
            return;
        };
        let Some((owner, repo_name)) = repo.github_remote.clone() else {
            return;
        };

        // Collect branches that need fetching (not already in-flight)
        let branches: Vec<String> = repo
            .worktrees
            .iter()
            .filter(|w| !w.is_main)
            .map(|w| {
                w.branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(&w.branch)
                    .to_string()
            })
            .filter(|b| !b.is_empty() && !repo.pr_loading.contains(b))
            .collect();

        // Mark as loading (separate mutable borrow)
        if let Some(repo_state) = self.repos.get_mut(repo_index) {
            for branch in &branches {
                repo_state.pr_loading.insert(branch.clone());
            }
        }

        for branch in branches {
            spawn::spawn_github_fetch(
                tx.clone(),
                client.clone(),
                repo_index,
                owner.clone(),
                repo_name.clone(),
                branch,
            );
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, level: StatusLevel) {
        self.status_message = Some((msg.into(), level, Instant::now()));
    }

    // ── update ────────────────────────────────────────────────────────────────

    pub fn update(&mut self, msg: Message, tx: &mpsc::Sender<Message>) {
        // Expire status messages after 5 seconds
        if let Some((_, _, at)) = &self.status_message {
            if at.elapsed().as_secs() > 5 {
                self.status_message = None;
            }
        }

        match msg {
            Message::Tick => {
                self.spinner_frame = (self.spinner_frame + 1) % 4;
            }

            Message::Resize(w, h) => {
                self.terminal_size = (w, h);
            }

            Message::Quit => {
                self.running = false;
            }

            Message::KeyEvent(key) => self.handle_key(key, tx),

            // ── Worktree loading ──────────────────────────────────────────────
            Message::WorktreesLoaded { repo_index, worktrees } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.worktrees = worktrees;
                    repo.load_state = LoadState::Loaded;
                    repo.rebuild_filter();
                }
                // Ensure GitHub client exists, then fetch PRs
                if self.repos.get(repo_index).and_then(|r| r.github_client.as_ref()).is_some() {
                    self.spawn_pr_fetches_for_repo(repo_index, tx);
                } else {
                    self.ensure_github_client(repo_index, tx);
                }
            }

            Message::WorktreesLoadFailed { repo_index, error } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.load_state = LoadState::Failed(error.clone());
                }
                self.set_status(format!("Failed to load worktrees: {}", error), StatusLevel::Error);
            }

            // ── GitHub client ready ───────────────────────────────────────────
            Message::GithubClientReady { repo_index, client } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.github_client = Some(client);
                }
                self.spawn_pr_fetches_for_repo(repo_index, tx);
            }

            // ── PR data ───────────────────────────────────────────────────────
            Message::PrInfoLoaded { repo_index, branch, pr } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.pr_loading.remove(&branch);
                    repo.pr_cache.insert(branch, pr);
                }
            }

            Message::PrInfoFailed { repo_index, branch, error: _ } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.pr_loading.remove(&branch);
                    // Don't insert None — keep whatever was cached before
                }
            }

            // ── Refresh triggers ──────────────────────────────────────────────
            Message::RefreshGitHub { repo_index } => {
                // Clear PR cache and re-fetch
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.pr_cache.clear();
                    repo.pr_loading.clear();
                }
                self.spawn_pr_fetches_for_repo(repo_index, tx);
            }

            Message::RefreshAll { repo_index } => {
                self.start_loading_repo(repo_index, tx);
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.pr_cache.clear();
                    repo.pr_loading.clear();
                }
            }

            // ── Worktree mutations ────────────────────────────────────────────
            Message::WorktreeCreated { repo_index, path: _ } => {
                self.set_status("Worktree created", StatusLevel::Info);
                self.start_loading_repo(repo_index, tx);
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.screen = Screen::WorktreeList;
                }
            }

            Message::WorktreeCreateFailed { repo_index: _, error } => {
                self.set_status(format!("Create failed: {}", error), StatusLevel::Error);
            }

            Message::WorktreeDeleted { repo_index, path: _ } => {
                self.set_status("Worktree deleted", StatusLevel::Info);
                self.start_loading_repo(repo_index, tx);
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.screen = Screen::WorktreeList;
                    repo.selected_index = 0;
                }
            }

            Message::WorktreeDeleteFailed { repo_index: _, error } => {
                self.set_status(format!("Delete failed: {}", error), StatusLevel::Error);
            }

            Message::SetupScriptFinished { repo_index: _, worktree_path: _, success, output } => {
                if success {
                    self.set_status("Setup script completed", StatusLevel::Info);
                } else {
                    self.set_status(
                        format!("Setup script failed: {}", output.lines().last().unwrap_or(&output)),
                        StatusLevel::Error,
                    );
                }
            }

            // ── Branch list ───────────────────────────────────────────────────
            Message::BranchesLoaded { repo_index, branches } => {
                if let Some(repo) = self.repos.get_mut(repo_index) {
                    repo.available_branches = branches;
                    repo.branches_loading = false;
                }
            }

            // ── Multi-repo ────────────────────────────────────────────────────
            Message::SwitchRepo(index) => {
                if index < self.repos.len() {
                    self.active_repo = index;
                    // Lazy-load if not yet loaded
                    let load_state = self.repos[index].load_state.clone();
                    if load_state == LoadState::Idle {
                        self.start_loading_repo(index, tx);
                    }
                }
            }

            Message::AddRepo(path) => {
                if let Ok(info) = crate::git::repository::discover_from(&path) {
                    let already = self.repos.iter().any(|r| r.repo_root == info.root);
                    if !already {
                        let repo_config = config::load_repo(&info.root).ok();
                        let root = info.root.clone();
                        let new_index = self.repos.len();
                        self.repos.push(RepoState::new(info, repo_config));

                        // Persist to global config
                        self.global_config.repos.push(crate::config::global::RepoEntry {
                            path: root.to_string_lossy().to_string(),
                            name: None,
                        });
                        let _ = config::save_global(&self.global_config);

                        self.active_repo = new_index;
                        self.start_loading_repo(new_index, tx);
                        self.set_status("Repository added", StatusLevel::Info);
                    } else {
                        self.set_status("Repository already in list", StatusLevel::Warning);
                    }
                } else {
                    self.set_status("Not a git repository", StatusLevel::Error);
                }
            }

            Message::RemoveRepo(index) => {
                if self.repos.len() > 1 {
                    self.repos.remove(index);
                    self.global_config.repos.retain(|_| true); // rebuild from repos
                    self.global_config.repos = self
                        .repos
                        .iter()
                        .map(|r| crate::config::global::RepoEntry {
                            path: r.repo_root.to_string_lossy().to_string(),
                            name: Some(r.repo_name.clone()),
                        })
                        .collect();
                    let _ = config::save_global(&self.global_config);
                    if self.active_repo >= self.repos.len() {
                        self.active_repo = self.repos.len() - 1;
                    }
                    self.set_status("Repository removed", StatusLevel::Info);
                }
            }
        }
    }

    // ── Key handling ──────────────────────────────────────────────────────────

    fn handle_key(&mut self, key: KeyEvent, tx: &mpsc::Sender<Message>) {
        // Global keys
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('c') {
            self.running = false;
            return;
        }

        // Screen-specific handling
        let screen = self
            .repo()
            .map(|r| r.screen.clone())
            .unwrap_or(Screen::WorktreeList);

        match screen {
            Screen::WorktreeList => self.handle_key_list(key, tx),
            Screen::CreateWorktree => self.handle_key_create(key, tx),
            Screen::ConfirmDelete(idx) => self.handle_key_delete(key, idx, tx),
            Screen::RepoManager => self.handle_key_repo_manager(key, tx),
        }
    }

    fn handle_key_list(&mut self, key: KeyEvent, tx: &mpsc::Sender<Message>) {
        // Search mode
        if let Some(repo) = self.repo() {
            if repo.search_active {
                return self.handle_key_search(key, tx);
            }
        }

        match key.code {
            KeyCode::Char('q') => self.running = false,

            // Navigation
            KeyCode::Char('j') | KeyCode::Down => {
                if let Some(r) = self.repo_mut() {
                    r.move_down();
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if let Some(r) = self.repo_mut() {
                    r.move_up();
                }
            }
            KeyCode::Char('g') => {
                if let Some(r) = self.repo_mut() {
                    r.move_top();
                }
            }
            KeyCode::Char('G') => {
                if let Some(r) = self.repo_mut() {
                    r.move_bottom();
                }
            }

            // Repo tab switching
            KeyCode::Tab => {
                let next = (self.active_repo + 1) % self.repos.len().max(1);
                let msg = Message::SwitchRepo(next);
                self.update(msg, tx);
            }
            KeyCode::BackTab => {
                let prev = if self.active_repo == 0 {
                    self.repos.len().saturating_sub(1)
                } else {
                    self.active_repo - 1
                };
                let msg = Message::SwitchRepo(prev);
                self.update(msg, tx);
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                let n = c as usize - '0' as usize;
                if n > 0 && n <= self.repos.len() {
                    let msg = Message::SwitchRepo(n - 1);
                    self.update(msg, tx);
                }
            }

            // Actions
            KeyCode::Char('n') => {
                let repo_index = self.active_repo;
                if let Some(r) = self.repos.get_mut(repo_index) {
                    r.screen = Screen::CreateWorktree;
                    r.create_dialog = CreateDialogState::default();
                    // Kick off branch load if not already loaded
                    if r.available_branches.is_empty() && !r.branches_loading {
                        r.branches_loading = true;
                        let root = r.repo_root.clone();
                        spawn::spawn_load_branches(tx.clone(), repo_index, root);
                    }
                }
            }
            KeyCode::Char('d') => {
                let idx = self.repo().and_then(|r| r.selected_worktree_index());
                if let Some(idx) = idx {
                    if let Some(r) = self.repo_mut() {
                        // Don't allow deleting the main worktree
                        if !r.worktrees[idx].is_main {
                            r.screen = Screen::ConfirmDelete(idx);
                            r.delete_also_branch = false;
                        }
                    }
                }
            }
            KeyCode::Char('o') => {
                // Open PR in browser
                if let Some(repo) = self.repo() {
                    if let Some(branch) = repo.selected_branch_short() {
                        if let Some(Some(pr)) = repo.pr_cache.get(&branch) {
                            if let Err(e) = open::that(&pr.url) {
                                self.set_status(format!("Failed to open browser: {}", e), StatusLevel::Error);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('z') => {
                // Open in editor
                if let Some(repo) = self.repo() {
                    if let Some(wt) = repo.selected_worktree() {
                        let path = wt.path.clone();
                        let editor = self.global_config.editor.clone();
                        let ssh_host = repo
                            .repo_config
                            .as_ref()
                            .and_then(|c| c.ssh_host.clone());
                        let use_ssh = self.global_config.editor_ssh;
                        let ssh = if use_ssh { ssh_host.as_deref() } else { None };

                        if let Err(e) = crate::terminal::launcher::open_editor(&path, &editor, ssh) {
                            self.set_status(format!("Failed to open editor: {}", e), StatusLevel::Error);
                        }
                    }
                }
            }
            KeyCode::Char('t') => {
                // Open terminal
                if let Some(repo) = self.repo() {
                    if let Some(wt) = repo.selected_worktree() {
                        let path = wt.path.clone();
                        let terminal = self.global_config.terminal.as_deref().map(|s| s.to_string());
                        if let Err(e) = crate::terminal::launcher::open_terminal(&path, terminal.as_deref()) {
                            self.set_status(format!("Failed to open terminal: {}", e), StatusLevel::Error);
                        }
                    }
                }
            }
            KeyCode::Char('r') => {
                let msg = Message::RefreshAll { repo_index: self.active_repo };
                self.update(msg, tx);
                self.set_status("Refreshing…", StatusLevel::Info);
            }
            KeyCode::Char('/') => {
                if let Some(r) = self.repo_mut() {
                    r.search_active = true;
                    r.search_query.clear();
                    r.rebuild_filter();
                }
            }
            KeyCode::Char('A') => {
                if let Some(r) = self.repo_mut() {
                    r.screen = Screen::RepoManager;
                }
            }
            KeyCode::Char('X') => {
                if self.repos.len() > 1 {
                    let idx = self.active_repo;
                    let msg = Message::RemoveRepo(idx);
                    self.update(msg, tx);
                }
            }
            _ => {}
        }
    }

    fn handle_key_search(&mut self, key: KeyEvent, _tx: &mpsc::Sender<Message>) {
        match key.code {
            KeyCode::Esc => {
                if let Some(r) = self.repo_mut() {
                    r.search_active = false;
                    r.search_query.clear();
                    r.rebuild_filter();
                }
            }
            KeyCode::Backspace => {
                if let Some(r) = self.repo_mut() {
                    r.search_query.pop();
                    r.rebuild_filter();
                }
            }
            KeyCode::Char(c) => {
                if let Some(r) = self.repo_mut() {
                    r.search_query.push(c);
                    r.rebuild_filter();
                }
            }
            KeyCode::Down => {
                if let Some(r) = self.repo_mut() {
                    r.move_down();
                }
            }
            KeyCode::Up => {
                if let Some(r) = self.repo_mut() {
                    r.move_up();
                }
            }
            _ => {}
        }
    }

    fn handle_key_create(&mut self, key: KeyEvent, tx: &mpsc::Sender<Message>) {
        let Some(repo) = self.repos.get(self.active_repo) else { return };
        let mode = repo.create_dialog.mode.clone();
        let active_field = repo.create_dialog.active_field.clone();
        let base_in_list = repo.create_dialog.base_in_list;

        match key.code {
            KeyCode::Esc => {
                if let Some(r) = self.repo_mut() {
                    r.screen = Screen::WorktreeList;
                }
            }

            KeyCode::Tab | KeyCode::BackTab => {
                match mode {
                    CreateMode::NewBranch => {
                        // Toggle active field between BranchName and BaseBranch
                        let r = self.repo_mut().unwrap();
                        r.create_dialog.active_field = match active_field {
                            CreateField::BranchName => CreateField::BaseBranch,
                            CreateField::BaseBranch => CreateField::BranchName,
                        };
                        r.create_dialog.base_in_list = false;
                    }
                    CreateMode::ExistingBranch => {
                        // Switch to NewBranch mode
                        let r = self.repo_mut().unwrap();
                        r.create_dialog = CreateDialogState {
                            mode: CreateMode::NewBranch,
                            ..CreateDialogState::default()
                        };
                        if r.available_branches.is_empty() && !r.branches_loading {
                            r.branches_loading = true;
                            let root = r.repo_root.clone();
                            let idx = self.active_repo;
                            spawn::spawn_load_branches(tx.clone(), idx, root);
                        }
                    }
                }
            }

            KeyCode::Up => {
                match (&mode, &active_field) {
                    (CreateMode::NewBranch, CreateField::BaseBranch) if base_in_list => {
                        let r = self.repo_mut().unwrap();
                        if r.create_dialog.base_branch_index == 0 {
                            r.create_dialog.base_in_list = false;
                        } else {
                            r.create_dialog.base_branch_index -= 1;
                        }
                    }
                    (CreateMode::ExistingBranch, _) => {
                        let r = self.repo_mut().unwrap();
                        r.create_dialog.move_list_up();
                    }
                    _ => {}
                }
            }

            KeyCode::Down => {
                match (&mode, &active_field) {
                    (CreateMode::NewBranch, CreateField::BaseBranch) if !base_in_list => {
                        // Enter the list
                        let r = self.repo_mut().unwrap();
                        r.create_dialog.base_in_list = true;
                        r.create_dialog.base_branch_index = 0;
                    }
                    (CreateMode::NewBranch, CreateField::BaseBranch) if base_in_list => {
                        let max = {
                            let r = self.repos.get(self.active_repo).unwrap();
                            r.create_dialog.filtered_branches(&r.available_branches).len()
                        };
                        let r = self.repo_mut().unwrap();
                        r.create_dialog.move_list_down(max);
                    }
                    (CreateMode::ExistingBranch, _) => {
                        let max = {
                            let r = self.repos.get(self.active_repo).unwrap();
                            r.create_dialog.filtered_branches(&r.available_branches).len()
                        };
                        let r = self.repo_mut().unwrap();
                        r.create_dialog.move_list_down(max);
                    }
                    _ => {}
                }
            }

            KeyCode::Backspace => {
                let r = self.repo_mut().unwrap();
                r.create_dialog.active_search_mut().pop();
                // Any edit resets list cursor back to text input
                if r.create_dialog.active_field == CreateField::BaseBranch {
                    r.create_dialog.base_in_list = false;
                    r.create_dialog.base_branch_index = 0;
                }
                if r.create_dialog.mode == CreateMode::ExistingBranch {
                    r.create_dialog.branch_list_index = 0;
                }
            }

            KeyCode::Char(c)
                if key.modifiers == KeyModifiers::NONE
                    || key.modifiers == KeyModifiers::SHIFT =>
            {
                let r = self.repo_mut().unwrap();
                r.create_dialog.active_search_mut().push(c);
                // Typing always moves cursor back to text input
                if r.create_dialog.active_field == CreateField::BaseBranch {
                    r.create_dialog.base_in_list = false;
                    r.create_dialog.base_branch_index = 0;
                }
                if r.create_dialog.mode == CreateMode::ExistingBranch {
                    r.create_dialog.branch_list_index = 0;
                }
            }

            KeyCode::Enter => {
                match (&mode, &active_field) {
                    // NewBranch / BranchName: move focus to BaseBranch
                    (CreateMode::NewBranch, CreateField::BranchName) => {
                        let branch = {
                            let r = self.repos.get(self.active_repo).unwrap();
                            r.create_dialog.new_branch_name.trim().to_string()
                        };
                        if branch.is_empty() {
                            self.set_status("Branch name cannot be empty", StatusLevel::Warning);
                        } else if let Some(r) = self.repo_mut() {
                            r.create_dialog.active_field = CreateField::BaseBranch;
                            r.create_dialog.base_in_list = false;
                        }
                    }

                    // NewBranch / BaseBranch / in list: pick item as base and create
                    (CreateMode::NewBranch, CreateField::BaseBranch) if base_in_list => {
                        let base = {
                            let repo = self.repos.get(self.active_repo).unwrap();
                            let filtered =
                                repo.create_dialog.filtered_branches(&repo.available_branches);
                            filtered
                                .get(repo.create_dialog.base_branch_index)
                                .map(|s| s.to_string())
                        };
                        if let Some(r) = self.repo_mut() {
                            r.create_dialog.base_branch_selected = base;
                        }
                        self.confirm_create(tx);
                    }

                    // NewBranch / BaseBranch / text input: use typed text as base and create
                    (CreateMode::NewBranch, CreateField::BaseBranch) => {
                        let base = {
                            let r = self.repos.get(self.active_repo).unwrap();
                            let s = r.create_dialog.base_branch_search.trim().to_string();
                            if s.is_empty() { None } else { Some(s) }
                        };
                        if let Some(r) = self.repo_mut() {
                            r.create_dialog.base_branch_selected = base;
                        }
                        self.confirm_create(tx);
                    }

                    // ExistingBranch: pick highlighted branch and create
                    (CreateMode::ExistingBranch, _) => {
                        let branch = {
                            let repo = self.repos.get(self.active_repo).unwrap();
                            let filtered =
                                repo.create_dialog.filtered_branches(&repo.available_branches);
                            filtered
                                .get(repo.create_dialog.branch_list_index)
                                .map(|s| (*s).clone())
                        };
                        if let Some(branch) = branch {
                            if let Some(r) = self.repo_mut() {
                                r.create_dialog.branch_search = branch;
                            }
                            self.confirm_create(tx);
                        } else {
                            self.set_status("No branch selected", StatusLevel::Warning);
                        }
                    }
                }
            }

            _ => {}
        }
    }

    fn confirm_create(&mut self, tx: &mpsc::Sender<Message>) {
        let Some(repo) = self.repo() else { return };

        let (branch, from_existing, base_branch) = match repo.create_dialog.mode {
            CreateMode::NewBranch => {
                let name = repo.create_dialog.new_branch_name.trim().to_string();
                let base = repo.create_dialog.base_branch_selected.clone();
                (name, false, base)
            }
            CreateMode::ExistingBranch => {
                let name = repo.create_dialog.branch_search.trim().to_string();
                (name, true, None)
            }
        };

        if branch.is_empty() {
            self.set_status("Branch name cannot be empty", StatusLevel::Warning);
            return;
        }

        let repo_root = repo.repo_root.clone();
        let repo_index = self.active_repo;

        let worktree_dir = config::resolve_worktree_base_dir(
            &self.global_config,
            repo.repo_config.as_ref(),
            &repo_root,
            &repo.repo_name,
        );
        let dir_name = branch.replace('/', "-");
        let worktree_path = worktree_dir.join(&dir_name);

        let copy_files = config::merged_copy_files(&self.global_config, repo.repo_config.as_ref());
        let setup_script = repo.repo_config.as_ref().and_then(|c| c.setup_script.clone());
        let main_worktree = repo.worktrees.iter().find(|w| w.is_main).map(|w| w.path.clone());

        let tx = tx.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::tasks::setup::create_worktree(
                &repo_root,
                &worktree_path,
                &branch,
                from_existing,
                base_branch.as_deref(),
            )
            .await
            {
                let _ = tx.send(Message::WorktreeCreateFailed { repo_index, error: e.to_string() }).await;
                return;
            }

            if let Some(main_path) = main_worktree {
                let _ = crate::tasks::setup::copy_files(&main_path, &worktree_path, &copy_files).await;
            }

            let _ = tx.send(Message::WorktreeCreated { repo_index, path: worktree_path.clone() }).await;

            if let Some(script) = setup_script {
                crate::tasks::setup::run_setup_script(worktree_path, script, tx, repo_index).await;
            }
        });
    }

    fn handle_key_delete(&mut self, key: KeyEvent, wt_index: usize, tx: &mpsc::Sender<Message>) {
        match key.code {
            KeyCode::Esc => {
                if let Some(r) = self.repo_mut() {
                    r.screen = Screen::WorktreeList;
                }
            }
            KeyCode::Char('b') | KeyCode::Char(' ') => {
                // Toggle "also delete branch"
                if let Some(r) = self.repo_mut() {
                    r.delete_also_branch = !r.delete_also_branch;
                }
            }
            KeyCode::Enter => {
                self.confirm_delete(wt_index, tx);
            }
            _ => {}
        }
    }

    fn confirm_delete(&mut self, wt_index: usize, tx: &mpsc::Sender<Message>) {
        let Some(repo) = self.repo() else { return };
        let Some(wt) = repo.worktrees.get(wt_index) else { return };
        if wt.is_main {
            self.set_status("Cannot delete the main worktree", StatusLevel::Warning);
            return;
        }

        let repo_root = repo.repo_root.clone();
        let path = wt.path.clone();
        let branch = if repo.delete_also_branch {
            Some(wt.branch.clone())
        } else {
            None
        };
        let repo_index = self.active_repo;
        let tx = tx.clone();

        tokio::spawn(async move {
            match crate::tasks::setup::delete_worktree(&repo_root, &path, branch.as_deref()).await {
                Ok(()) => {
                    let _ = tx.send(Message::WorktreeDeleted { repo_index, path }).await;
                }
                Err(e) => {
                    let _ = tx.send(Message::WorktreeDeleteFailed { repo_index, error: e.to_string() }).await;
                }
            }
        });
    }

    fn handle_key_repo_manager(&mut self, key: KeyEvent, _tx: &mpsc::Sender<Message>) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if let Some(r) = self.repo_mut() {
                    r.screen = Screen::WorktreeList;
                }
            }
            _ => {}
        }
    }
}

fn expand_tilde(path: &str) -> String {
    if path.starts_with("~/") {
        let home = dirs::home_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        format!("{}/{}", home, &path[2..])
    } else {
        path.to_string()
    }
}
