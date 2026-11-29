//! Aura Harness — the DeepSeek harness as a standalone desktop app.
//!
//! This crate owns all disk I/O (config, credentials, sessions) and the tokio
//! runtime; `harness-core` stays GUI-free and testable.

mod commands;
mod engine_bridge;
mod layout;
mod markdown;
mod preview;
mod terminal;
mod theme;
mod ui;

use std::collections::BTreeMap;
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::Duration;

use eframe::egui;
use egui_commonmark::CommonMarkCache;
use harness_core::agent::{self, Approval, LoopEvent, LoopInput};
use harness_core::api::{ChatOptions, Message};
use harness_core::attach::{self, Attachment};
use harness_core::config::{self, Config, EffortChoice, ModelChoice, Plugins};
use harness_core::mcp::{self, McpConnection, McpServerBoot};
use harness_core::session::{sessions_dir, Session, SessionHeader};
use harness_core::tools::{self, ToolRegistry};
use tokio::sync::Mutex;

use ui::chat::LiveTurn;
use ui::settings::{AvailableServer, SettingsAction};
use ui::sidebar::SidebarAction;
use ui::{RightTab, ToolCard};

/// Window icon, embedded so the binary is self-contained.
const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon.rgba");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Chat,
    Settings,
}

/// A finished online search delivered on a channel: (query, entries, warning).
type OnlineResult = (
    String,
    Vec<harness_core::online::OnlineEntry>,
    Option<String>,
);

/// A provider's live model answer: (provider id, report_error, models or error).
type ModelFetchResult = (
    String,
    bool,
    Result<Vec<harness_core::models::ModelInfo>, String>,
);

pub struct App {
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) http: reqwest::Client,

    pub(crate) config: Config,
    pub(crate) plugins: Plugins,
    pub(crate) api_key: Option<String>,

    pub(crate) sessions: Vec<SessionHeader>,
    pub(crate) session: Option<Session>,

    pub(crate) draft: String,
    /// One-shot: the composer grabs keyboard focus on the next frame.
    pub(crate) focus_composer: bool,
    pub(crate) attachments: Vec<Attachment>,
    pub(crate) model: ModelChoice,
    pub(crate) effort: EffortChoice,

    /// Full provider → model factory, opened from the composer or Settings.
    pub(crate) model_factory: ui::model_factory::ModelFactoryState,
    pub(crate) model_fetch_tx: std_mpsc::Sender<ModelFetchResult>,
    pub(crate) model_fetch_rx: std_mpsc::Receiver<ModelFetchResult>,

    /// Voice: microphone capture, transcription and speech playback.
    pub(crate) voice_status: ui::input::VoiceStatus,
    pub(crate) recorder: Option<harness_core::voice::Recorder>,
    pub(crate) stt_rx: Option<std_mpsc::Receiver<Result<String, String>>>,
    pub(crate) voice_result_rx: Option<std_mpsc::Receiver<Result<(), String>>>,
    pub(crate) speaking: bool,

    pub(crate) live: LiveTurn,
    pub(crate) live_steps: Vec<harness_core::agent::AgentStep>,
    pub(crate) chat_subagents: Vec<harness_core::agent::SubagentProgress>,
    pub(crate) cards: Vec<ToolCard>,
    pub(crate) busy: bool,
    pub(crate) events: Option<tokio::sync::mpsc::Receiver<LoopEvent>>,
    pub(crate) approvals: Option<tokio::sync::mpsc::Sender<Approval>>,

    pub(crate) registry: ToolRegistry,
    pub(crate) mcp: Arc<Mutex<BTreeMap<String, McpConnection>>>,
    pub(crate) mcp_status: Vec<String>,
    pub(crate) mcp_rx: Option<tokio::sync::mpsc::UnboundedReceiver<McpServerBoot>>,
    pub(crate) mcp_failures: Vec<String>,
    pub(crate) mcp_errors: BTreeMap<String, String>,
    pub(crate) mcp_tool_counts: BTreeMap<String, usize>,
    pub(crate) mcp_connecting: std::collections::BTreeSet<String>,

    pub(crate) view: View,
    pub(crate) key_input: String,
    pub(crate) error: Option<String>,
    /// Success notes (green), e.g. "added X from GitHub".
    pub(crate) status: Option<String>,
    pub(crate) md_cache: CommonMarkCache,
    /// Decoded attachment thumbnails shown in the transcript.
    pub(crate) image_cache: ui::chat::ImageCache,

    /// MCP servers found on this machine but not yet configured here.
    pub(crate) available: Vec<AvailableServer>,
    /// Theme currently painted, so a change repaints at once.
    pub(crate) applied_theme: harness_core::config::ThemeChoice,
    /// The Aura mark, loaded from the real artwork.
    pub(crate) logo: Option<egui::TextureHandle>,
    pub(crate) bg_loaded_path: String,
    pub(crate) bg_texture: Option<egui::TextureHandle>,
    /// True while panels are blended over the background image.
    pub(crate) bg_blend_active: bool,
    /// Last background values written to disk.
    pub(crate) bg_saved_image: String,
    pub(crate) bg_saved_opacity: f32,
    pub(crate) bg_saved_auto_approve: bool,
    /// Popup window state for the plugin browser.
    pub(crate) show_browser: bool,
    /// Right-click rename: the conversation being renamed and its edit buffer.
    pub(crate) renaming: Option<String>,
    pub(crate) rename_buf: String,
    pub(crate) right_panel: bool,
    pub(crate) right_tab: RightTab,
    /// The Members crew: parallel agent loops over one task.
    pub(crate) swarm: ui::members::Swarm,
    /// Graphical 4-lane Kanban popup window state.
    pub(crate) kanban: ui::kanban::KanbanState,
    /// The task typed in the Members panel. Kept out of the composer so a
    /// crew run never competes with an open chat.
    pub(crate) crew_task: String,
    pub(crate) file_tree: ui::filetree::FileTreeState,
    pub(crate) preview: ui::preview::PreviewState,
    pub(crate) workspace_mode: ui::editor::WorkspaceMode,
    pub(crate) editor: ui::editor::EditorState,
    pub(crate) terminal: terminal::TerminalManager,
    pub(crate) catalog_query: String,
    pub(crate) catalog_category: String,
    /// Launch line typed in the browser's manual field.
    pub(crate) browser_line: String,
    /// Live online search results (registry + GitHub).
    pub(crate) online: ui::plugin_browser::OnlineResults,
    /// Receives finished online searches: (query, entries, warning).
    pub(crate) online_rx: Option<std_mpsc::Receiver<OnlineResult>>,
    /// When the query last changed, for the search debounce.
    pub(crate) online_dirty_since: Option<std::time::Instant>,
    /// Receives the downloaded agenttool.sh directory.
    pub(crate) directory_rx: Option<std_mpsc::Receiver<Vec<harness_core::online::OnlineEntry>>>,
    /// The agenttool.sh directory, downloaded once at startup.
    pub(crate) directory: Vec<harness_core::online::OnlineEntry>,
    /// Receives GitHub README analyses for paste-to-install.
    pub(crate) analyze_rx:
        Option<std_mpsc::Receiver<Result<harness_core::online::DerivedPlugin, String>>>,

    /// Answers from slash commands, newest last, rendered under the transcript.
    pub(crate) notes: Vec<commands::CommandNote>,
    /// The `/` palette: whether it is open and which row is highlighted.
    pub(crate) palette: ui::palette::PaletteState,
    /// The `aura sidecar` worker, started the first time a command needs it.
    pub(crate) engine: Option<engine_bridge::EngineBridge>,
    /// The command currently running on the engine, shown in the status line.
    pub(crate) command_busy: Option<String>,
    /// Read each finished answer aloud (the TUI's `:speak`).
    pub(crate) speak_replies: bool,
    /// Answer text waiting to be spoken once the frame can reach the context.
    pub(crate) pending_speak: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new_with_ctx(&cc.egui_ctx, true)
    }

    pub fn new_embedded(ctx: &egui::Context) -> Self {
        Self::new_with_ctx(ctx, false)
    }

    pub fn update_inside(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.render_app(&ctx, Some(ui));
    }

    fn new_with_ctx(ctx: &egui::Context, standalone: bool) -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");

        // First run: drop a commented config + plugins file to edit.
        let _ = config::ensure_templates();

        // Older builds created every chat as "New chat" and never titled it
        // from the first prompt. Repair those sessions once, on launch.
        repair_untitled_sessions();

        let config = Config::load().unwrap_or_default();
        harness_core::provider::set_custom_providers(config.custom_providers.clone());
        let (model_fetch_tx, model_fetch_rx) = std_mpsc::channel();
        let auto_approve = config.auto_approve;
        let project_root = config.project_root.trim().to_string();
        let show_hidden = config.show_hidden_files;
        let right_tab = match config.right_panel_tab.trim() {
            "preview" => RightTab::Preview,
            "plugins" => RightTab::Plugins,
            "members" => RightTab::Members,
            _ => RightTab::Files,
        };
        if standalone {
            theme::install_fonts(ctx);
            theme::apply(ctx, config.theme);
        }
        let plugins = config::with_chrome_plugin(config::with_default_plugins(
            Plugins::load().unwrap_or_default(),
        ));
        let api_key = config::load_api_key();
        let sessions = Session::list_all().unwrap_or_default();

        let model = config.model;
        let effort = config.reasoning_effort;
        let theme_choice = config.theme;
        let key_input = api_key.clone().unwrap_or_default();

        // Optional deep link used by scripts and screenshot checks:
        // AURA_HARNESS_OPEN_SESSION=<session id> opens that chat at launch.
        let initial_session = std::env::var("AURA_HARNESS_OPEN_SESSION")
            .ok()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .and_then(|id| Session::load(&sessions_dir().join(format!("{id}.jsonl"))).ok());

        let mut app = Self {
            rt: runtime,
            http: reqwest::Client::new(),
            config,
            plugins,
            api_key,
            sessions,
            session: initial_session,
            draft: String::new(),
            focus_composer: true,
            attachments: Vec::new(),
            model,
            effort,
            model_factory: ui::model_factory::ModelFactoryState::default(),
            model_fetch_tx,
            model_fetch_rx,
            voice_status: ui::input::VoiceStatus::Idle,
            recorder: None,
            stt_rx: None,
            voice_result_rx: None,
            speaking: false,
            live: LiveTurn::default(),
            live_steps: Vec::new(),
            chat_subagents: Vec::new(),
            cards: Vec::new(),
            busy: false,
            events: None,
            approvals: None,
            registry: ToolRegistry::new(auto_approve),
            mcp: Arc::new(Mutex::new(BTreeMap::new())),
            mcp_status: Vec::new(),
            mcp_rx: None,
            mcp_failures: Vec::new(),
            mcp_errors: BTreeMap::new(),
            mcp_tool_counts: BTreeMap::new(),
            mcp_connecting: std::collections::BTreeSet::new(),
            view: if key_is_set(&key_input) {
                View::Chat
            } else {
                View::Settings
            },
            key_input,
            error: None,
            status: None,
            md_cache: CommonMarkCache::default(),
            image_cache: ui::chat::ImageCache::new(),
            available: Vec::new(),
            applied_theme: theme_choice,
            logo: load_logo(ctx),
            bg_loaded_path: String::new(),
            bg_texture: None,
            bg_blend_active: false,
            bg_saved_image: String::new(),
            bg_saved_opacity: -1.0,
            bg_saved_auto_approve: false,
            show_browser: false,
            renaming: None,
            rename_buf: String::new(),
            right_panel: true,
            right_tab,
            swarm: ui::members::Swarm::new(),
            kanban: ui::kanban::KanbanState {
                open: std::env::var("AURA_HARNESS_OPEN_KANBAN").is_ok_and(|v| v == "1"),
                ..Default::default()
            },
            crew_task: String::new(),
            file_tree: ui::filetree::FileTreeState::new(if project_root.is_empty() {
                std::path::PathBuf::from(".")
            } else {
                std::path::PathBuf::from(project_root)
            })
            .with_hidden(show_hidden),
            preview: ui::preview::PreviewState::new(),
            workspace_mode: ui::editor::WorkspaceMode::default(),
            editor: ui::editor::EditorState::default(),
            terminal: terminal::TerminalManager::default(),
            catalog_query: String::new(),
            catalog_category: String::new(),
            browser_line: String::new(),
            online: ui::plugin_browser::OnlineResults::default(),
            online_rx: None,
            online_dirty_since: None,
            directory_rx: None,
            directory: Vec::new(),
            analyze_rx: None,
            notes: Vec::new(),
            palette: ui::palette::PaletteState::default(),
            engine: None,
            command_busy: None,
            speak_replies: false,
            pending_speak: None,
        };
        app.refresh_available();

        app.registry = tools::from_plugins(&app.plugins, app.config.auto_approve);
        app.boot_mcp();
        app.boot_directory();
        app.fetch_all_ready_models(true);
        if let Ok(mode) = std::env::var("AURA_HARNESS_OPEN_MODEL_FACTORY") {
            let m = mode.trim();
            if m.eq_ignore_ascii_case("free") || m.eq_ignore_ascii_case("kilocode") {
                app.model_factory
                    .open_free_pools(&app.config.custom_providers);
                app.start_model_fetch("kilocode");
            } else if m == "1" {
                app.open_model_factory();
            }
        }
        if let Ok(ide) = std::env::var("AURA_HARNESS_OPEN_IDE") {
            let v = ide.trim().to_ascii_lowercase();
            if matches!(v.as_str(), "1" | "split" | "code" | "true") {
                app.view = View::Chat;
                app.workspace_mode = if v == "code" {
                    ui::editor::WorkspaceMode::Code
                } else {
                    ui::editor::WorkspaceMode::Split
                };
                let cwd = app.workspace_dir();
                let candidates = [
                    cwd.join("Cargo.toml"),
                    cwd.join("crates/harness-app/src/main.rs"),
                ];
                let mut opened_any = false;
                for c in candidates {
                    if c.is_file() && app.editor.open_file(&c).is_ok() {
                        opened_any = true;
                    }
                }
                if !opened_any {
                    app.editor.new_untitled();
                }
                app.terminal.open = true;
                app.terminal.ensure_tab(&cwd);
            }
        }
        app
    }

    pub(crate) fn workspace_dir(&self) -> std::path::PathBuf {
        let root = &self.file_tree.root;
        if root.as_os_str().is_empty() {
            std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
        } else {
            root.canonicalize().unwrap_or_else(|_| root.clone())
        }
    }

    /// Open a file into the code editor via the app's tokio runtime (`AsyncFileDialog`).
    pub(crate) fn editor_open_dialog(&mut self) {
        let dir = self.workspace_dir();
        let picked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.rt.block_on(async {
                rfd::AsyncFileDialog::new()
                    .set_title("Open file in Aura Code Editor")
                    .set_directory(&dir)
                    .pick_file()
                    .await
            })
        }));
        match picked {
            Ok(Some(handle)) => {
                let p = handle.path().to_path_buf();
                if let Err(e) = self.editor.open_file(&p) {
                    self.editor.set_status(e, true);
                }
            }
            Ok(None) => {}
            Err(_) => {
                self.editor
                    .set_status("file dialog failed to open (desktop portal error)", true);
            }
        }
    }

    /// Save an untitled editor buffer to a picked path via the tokio runtime.
    pub(crate) fn editor_save_as_dialog(&mut self, close_tab_after: Option<usize>) {
        let dir = self.workspace_dir();
        let suggested = self
            .editor
            .active_buffer()
            .map(|b| b.title.clone())
            .unwrap_or_else(|| "untitled.txt".to_string());
        let picked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.rt.block_on(async {
                rfd::AsyncFileDialog::new()
                    .set_title("Save file")
                    .set_directory(&dir)
                    .set_file_name(&suggested)
                    .save_file()
                    .await
            })
        }));
        match picked {
            Ok(Some(handle)) => {
                let target = handle.path().to_path_buf();
                if let Some(saved_path) = self.editor.save_active_as(&target) {
                    if let Some(parent) = saved_path.parent() {
                        self.file_tree.expanded.insert(parent.to_path_buf());
                    }
                    self.preview.force_rescan(&dir);
                    if let Some(idx) = close_tab_after {
                        self.editor.force_close_tab(idx);
                    }
                }
            }
            Ok(None) => {}
            Err(_) => {
                self.editor
                    .set_status("save dialog failed to open (desktop portal error)", true);
            }
        }
    }

    // ---- sessions ---------------------------------------------------------

    /// Start a fresh conversation. If a turn is still streaming, stop it first
    /// so its events cannot land in the new chat; the partial answer is kept
    /// in the old conversation.
    fn new_session(&mut self) {
        // Clicking + twice should not pile up identical empty chats.
        let already_blank = self
            .session
            .as_ref()
            .is_some_and(|s| s.messages.is_empty() && s.header.title.trim() == "New chat");
        if already_blank {
            self.stop();
            self.live.clear();
            self.live_steps.clear();
            self.chat_subagents.clear();
            self.cards.clear();
            self.error = None;
            self.focus_composer = true;
            return;
        }

        // Unconditional: a turn can be between `Finished` and `TurnComplete`,
        // and its last event must not land in the new chat.
        self.stop();

        let fresh = Session::new("New chat");
        // Save it at once so it appears in the sidebar; the title becomes the
        // first prompt when the user sends.
        let _ = fresh.save();
        self.session = Some(fresh);
        self.refresh_sessions();
        self.live.clear();
        self.live_steps.clear();
        self.chat_subagents.clear();
        self.cards.clear();
        self.error = None;
        self.focus_composer = true;
    }

    fn open_session(&mut self, id: &str) {
        // Switching chats must not leave the old stream feeding this one.
        self.stop();
        let path = sessions_dir().join(format!("{id}.jsonl"));
        match Session::load(&path) {
            Ok(s) => {
                self.session = Some(s);
                self.live.clear();
                self.live_steps.clear();
                self.chat_subagents.clear();
                self.cards.clear();
                self.error = None;
            }
            Err(e) => self.error = Some(format!("could not open conversation: {e}")),
        }
    }

    fn delete_session(&mut self, id: &str) {
        if self.session.as_ref().map(|s| s.header.id.as_str()) == Some(id) {
            self.stop();
        }
        let path = sessions_dir().join(format!("{id}.jsonl"));
        if let Err(e) = std::fs::remove_file(&path) {
            self.error = Some(format!("could not delete conversation: {e}"));
        }
        if self.session.as_ref().map(|s| s.header.id.as_str()) == Some(id) {
            self.session = None;
        }
        self.refresh_sessions();
    }

    /// Take the edited title out of the buffer, leaving it clean for next time.
    fn take_rename(&mut self, _id: &str) -> Option<String> {
        let title = self.rename_buf.trim().to_string();
        self.rename_buf = String::new();
        Some(title)
    }

    /// Rename a conversation on disk (header line) and, if open, in memory.
    fn rename_session(&mut self, id: &str, title: &str) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        let path = sessions_dir().join(format!("{id}.jsonl"));
        match Session::load(&path) {
            Ok(mut session) => {
                if let Err(e) = session.set_title(title).and_then(|_| session.save()) {
                    self.error = Some(format!("could not rename conversation: {e}"));
                }
            }
            Err(e) => self.error = Some(format!("could not rename conversation: {e}")),
        }
        if self.session.as_ref().map(|s| s.header.id.as_str()) == Some(id) {
            if let Some(open) = self.session.as_mut() {
                let _ = open.set_title(title);
            }
        }
        self.refresh_sessions();
    }

    fn refresh_sessions(&mut self) {
        self.sessions = Session::list_all().unwrap_or_default();
    }

    fn persist(&mut self) {
        if let Some(session) = &self.session {
            if let Err(e) = session.save() {
                self.error = Some(format!("could not save conversation: {e}"));
            }
            self.refresh_sessions();
        }
    }

    // ---- plugins ----------------------------------------------------------

    /// Connect initial startup MCP servers off-thread; on-demand servers stay
    /// in standby until work demands them.
    fn boot_mcp(&mut self) {
        let servers: BTreeMap<String, harness_core::config::McpServer> = self
            .plugins
            .mcp
            .iter()
            .filter(|(n, s)| s.boots_at_startup(n))
            .map(|(n, s)| (n.clone(), s.clone()))
            .collect();
        let conns = Arc::clone(&self.mcp);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.mcp_rx = Some(rx);
        self.mcp_errors.clear();
        self.mcp_failures.clear();
        self.mcp_tool_counts.clear();
        self.mcp_connecting = servers.keys().cloned().collect();
        self.rebuild_mcp_status();

        if let Ok(mut guard) = conns.try_lock() {
            guard.clear();
        }
        if !servers.is_empty() {
            self.rt.spawn(async move {
                mcp::connect_streaming(servers, tx).await;
            });
        }
    }

    /// Connect any enabled on-demand MCP servers that the current prompt or
    /// workspace needs, waiting briefly so their tools are available on turn 1.
    fn ensure_mcp_for_work(&mut self, prompt: &str, workspace: Option<&std::path::Path>) {
        let needed = mcp::needed_mcp_servers(prompt, workspace, &self.plugins.mcp);
        let mut to_boot = BTreeMap::new();
        for name in needed {
            if self.mcp_tool_counts.contains_key(&name)
                || self.mcp_connecting.contains(&name)
                || self.mcp_errors.contains_key(&name)
            {
                continue;
            }
            if let Some(srv) = self.plugins.mcp.get(&name) {
                if srv.enabled {
                    to_boot.insert(name.clone(), srv.clone());
                    self.mcp_connecting.insert(name);
                }
            }
        }
        if to_boot.is_empty() {
            return;
        }
        self.rebuild_mcp_status();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let boots = self.rt.block_on(async move {
            let mut out = Vec::new();
            let handle = tokio::spawn(async move {
                mcp::connect_streaming(to_boot, tx).await;
            });
            let deadline = tokio::time::sleep(std::time::Duration::from_millis(3500));
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    _ = &mut deadline => break,
                    msg = rx.recv() => {
                        match msg {
                            Some(b) => out.push(b),
                            None => break,
                        }
                    }
                }
            }
            let _ = handle.await;
            while let Ok(b) = rx.try_recv() {
                out.push(b);
            }
            out
        });

        for boot in boots {
            self.mcp_connecting.remove(&boot.name);
            let count = boot.tools.len();
            if let Some(conn) = boot.conn {
                let mut guard = self.rt.block_on(self.mcp.lock());
                guard.insert(boot.name.clone(), conn);
            }
            for tool in boot.tools {
                self.registry.register(tool);
            }
            if count > 0 || boot.error.is_none() {
                self.mcp_tool_counts.insert(boot.name.clone(), count);
            }
            if let Some(err) = boot.error {
                self.mcp_errors.insert(boot.name.clone(), err);
            } else {
                self.mcp_errors.remove(&boot.name);
            }
        }
        self.rebuild_mcp_status();
    }

    fn rebuild_mcp_status(&mut self) {
        self.mcp_status = self
            .plugins
            .mcp
            .iter()
            .map(|(name, server)| {
                if !server.enabled {
                    format!("{name} — disabled")
                } else if self.mcp_connecting.contains(name) {
                    format!("{name} — connecting…")
                } else if let Some(err) = self.mcp_errors.get(name) {
                    format!("{name} — failed ({err})")
                } else if let Some(t) = self.mcp_tool_counts.get(name) {
                    format!("{name} — connected ({t} tools)")
                } else {
                    format!("{name} — standby (on demand)")
                }
            })
            .collect();
        self.mcp_failures = self
            .mcp_errors
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
    }

    /// Fold finished MCP server handshakes into the live registry as they arrive.
    fn absorb_mcp(&mut self) {
        let mut updates = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = self.mcp_rx.as_mut() {
            loop {
                match rx.try_recv() {
                    Ok(boot) => updates.push(boot),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        } else {
            return;
        }
        if disconnected {
            self.mcp_rx = None;
        }
        if updates.is_empty() && !disconnected {
            return;
        }
        for boot in updates {
            self.mcp_connecting.remove(&boot.name);
            let count = boot.tools.len();
            if let Some(conn) = boot.conn {
                let mut guard = self.rt.block_on(self.mcp.lock());
                guard.insert(boot.name.clone(), conn);
            }
            for tool in boot.tools {
                self.registry.register(tool);
            }
            if count > 0 || boot.error.is_none() {
                self.mcp_tool_counts.insert(boot.name.clone(), count);
            }
            if let Some(err) = boot.error {
                self.mcp_errors.insert(boot.name.clone(), err);
            } else {
                self.mcp_errors.remove(&boot.name);
            }
        }
        if disconnected {
            self.mcp_connecting.clear();
        }
        self.rebuild_mcp_status();
    }

    fn reconnect(&mut self) {
        self.registry = tools::from_plugins(&self.plugins, self.config.auto_approve);
        self.boot_mcp();
    }

    /// Download the agenttool.sh directory once, in the background.
    fn boot_directory(&mut self) {
        let http = self.http.clone();
        let (tx, rx) = std_mpsc::channel();
        self.directory_rx = Some(rx);
        self.rt.spawn(async move {
            let entries = harness_core::online::fetch_directory(&http).await;
            let _ = tx.send(entries);
        });
    }

    /// Kick an online search when the query has settled (250 ms debounce).
    fn pump_online_search(&mut self) {
        // Drain any finished search.
        if let Some(rx) = self.online_rx.as_ref() {
            if let Ok((query, entries, warning)) = rx.try_recv() {
                self.online_rx = None;
                self.online.busy = false;
                self.online.query = query;
                self.online.entries = entries;
                self.online.warning = warning;
            }
        }

        let q = self.catalog_query.trim().to_string();
        if q.len() < 2 || self.online.busy {
            self.online_dirty_since = None;
            return;
        }
        // Already showing results for this exact query.
        if self.online.query.eq_ignore_ascii_case(&q) && self.online_rx.is_none() {
            self.online_dirty_since = None;
            return;
        }

        match self.online_dirty_since {
            None => self.online_dirty_since = Some(std::time::Instant::now()),
            Some(since) if since.elapsed() >= Duration::from_millis(250) => {
                self.online_dirty_since = None;
                let http = self.http.clone();
                let query = q.clone();
                let (tx, rx) = std_mpsc::channel();
                self.online_rx = Some(rx);
                self.online.busy = true;
                self.rt.spawn(async move {
                    let (entries, warning) = harness_core::online::search(&query, &http).await;
                    let _ = tx.send((query, entries, warning));
                });
            }
            Some(_) => {} // still settling
        }
    }

    /// Drain the directory download when it lands.
    fn pump_directory(&mut self) {
        if let Some(rx) = self.directory_rx.as_ref() {
            if let Ok(entries) = rx.try_recv() {
                self.directory_rx = None;
                self.directory = entries;
            }
        }
    }

    /// Drain a GitHub README analysis; auto-add on success.
    fn pump_analyze(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.analyze_rx.as_ref() else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        self.analyze_rx = None;
        match result {
            Ok(derived) => {
                self.status = Some(format!(
                    "added “{}” from {} — {}",
                    derived.name, derived.repo_url, derived.launch_line
                ));
                self.add_mcp_server(&derived.name, &derived.launch_line);
                self.browser_line.clear();
            }
            Err(e) => self.error = Some(format!("GitHub analyze: {e}")),
        }
        ctx.request_repaint();
    }

    /// Analyze a pasted GitHub link, then add what the README offers.
    fn start_analyze(&mut self, url: &str) {
        let http = self.http.clone();
        let url = url.to_string();
        let (tx, rx) = std_mpsc::channel();
        self.analyze_rx = Some(rx);
        self.rt.spawn(async move {
            let result = harness_core::online::analyze_github(&url, &http).await;
            let _ = tx.send(result);
        });
    }

    fn apply_browser_action(
        &mut self,
        action: ui::plugin_browser::BrowserAction,
        ctx: &egui::Context,
    ) {
        match action {
            ui::plugin_browser::BrowserAction::Add { name, line } => {
                self.add_mcp_server(&name, &line);
            }
            ui::plugin_browser::BrowserAction::AddJson(servers) => {
                self.add_mcp_json(servers);
            }
            ui::plugin_browser::BrowserAction::Analyze(url) => {
                self.start_analyze(&url);
            }
            ui::plugin_browser::BrowserAction::Open(url) => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }

    /// Add (or replace) an MCP server from a launch line, validate, persist, reconnect.
    fn add_mcp_server(&mut self, name: &str, line: &str) {
        let mut argv = config::split_args(line);
        if argv.is_empty() {
            self.error = Some("a plugin needs a command to run".into());
            return;
        }
        let command = argv.remove(0);
        if let Err(reason) = config::validate_mcp_command(&command, &argv) {
            self.error = Some(reason);
            return;
        }
        let name = config::normalize_name(name);
        self.plugins.mcp.insert(
            name.clone(),
            config::McpServer {
                command,
                args: argv,
                env: Default::default(),
                enabled: true,
                startup: Default::default(),
            },
        );
        self.browser_line.clear();
        match self.plugins.save() {
            Ok(()) => {
                self.error = None;
                self.status = Some(format!("Added plugin “{name}” and connecting…"));
            }
            Err(e) => self.error = Some(format!("could not save plugins: {e}")),
        }
        self.refresh_available();
        self.reconnect();
    }

    fn add_mcp_json(&mut self, servers: Vec<(String, config::McpServer)>) {
        let mut added = Vec::new();
        for (name, srv) in servers {
            if let Err(reason) = config::validate_mcp_command(&srv.command, &srv.args) {
                self.error = Some(format!("{name}: {reason}"));
                continue;
            }
            self.plugins.mcp.insert(name.clone(), srv);
            added.push(name);
        }
        if added.is_empty() {
            return;
        }
        self.browser_line.clear();
        if let Err(e) = self.plugins.save() {
            self.error = Some(format!("could not save plugins: {e}"));
        } else {
            self.error = None;
            self.status = Some(format!("Imported {} plugin(s): {}", added.len(), added.join(", ")));
        }
        self.refresh_available();
        self.reconnect();
    }

    fn import_aura_mcp(&mut self) {
        let found = config::aura_code_servers();
        if found.is_empty() {
            self.status = Some("No servers found in ~/.aura/mcp.json".into());
            return;
        }
        let mut count = 0usize;
        for (name, srv) in found {
            if config::validate_mcp_command(&srv.command, &srv.args).is_ok() {
                self.plugins.mcp.insert(name, srv);
                count += 1;
            }
        }
        if let Err(e) = self.plugins.save() {
            self.error = Some(format!("could not save plugins: {e}"));
        } else {
            self.error = None;
            self.status = Some(format!("Imported {count} server(s) from ~/.aura/mcp.json"));
        }
        self.refresh_available();
        self.reconnect();
    }

    fn disable_failing_mcp(&mut self) {
        let mut count = 0usize;
        for name in self.mcp_errors.keys() {
            if let Some(srv) = self.plugins.mcp.get_mut(name) {
                if srv.enabled {
                    srv.enabled = false;
                    count += 1;
                }
            }
        }
        if count > 0 {
            let _ = self.plugins.save();
            self.status = Some(format!("Disabled {count} failing MCP server(s)"));
            self.reconnect();
        }
    }

    /// Servers already configured for other Aura agents, minus the ones here.
    fn refresh_available(&mut self) {
        self.available = config::aura_code_servers()
            .into_iter()
            .filter(|(name, _)| !self.plugins.mcp.contains_key(name))
            .map(|(name, server)| AvailableServer {
                name,
                command: server.command,
                args: server.args,
            })
            .collect();
    }

    fn plugin_status_line(&self) -> String {
        let mcp_up = self
            .mcp_status
            .iter()
            .filter(|l| l.contains("— connected"))
            .count();
        let mcp_enabled = self.plugins.mcp.values().filter(|s| s.enabled).count();
        if !self.mcp_connecting.is_empty() {
            format!(
                "{} tools · {mcp_up}/{mcp_enabled} MCP (connecting…)",
                self.registry.len()
            )
        } else {
            format!(
                "{} tools · {mcp_up}/{mcp_enabled} MCP servers",
                self.registry.len()
            )
        }
    }

    // ---- model factory ----------------------------------------------------

    /// Open the factory on the provider that owns the current model, and
    /// immediately trigger concurrent live `/models` fetches for ready providers.
    fn open_model_factory(&mut self) {
        let model_id = if self.config.model_id.trim().is_empty() {
            "deepseek-flash".to_string()
        } else {
            self.config.model_id.trim().to_string()
        };
        self.model_factory
            .open_for(&model_id, &self.config.custom_providers);
        self.fetch_all_ready_models(true);
    }

    fn fetch_all_ready_models(&mut self, include_locals: bool) {
        let ids: Vec<String> = harness_core::models::PROVIDERS
            .iter()
            .filter(|spec| {
                spec.live
                    && ((!spec.local && harness_core::models::is_configured(spec))
                        || (include_locals && spec.local))
            })
            .map(|spec| spec.id.to_string())
            .collect();
        for id in ids {
            let report_error = harness_core::models::provider(&id)
                .map(|s| !s.local || id == self.model_factory.selected_provider)
                .unwrap_or(true);
            self.start_model_fetch_inner(&id, report_error);
        }
        let custom_ids: Vec<String> = self
            .config
            .custom_providers
            .iter()
            .map(|c| c.id.clone())
            .collect();
        for id in custom_ids {
            self.start_model_fetch_inner(&id, true);
        }
        // Also ensure the currently viewed provider fetches if ready.
        let selected = self.model_factory.selected_provider.clone();
        self.start_model_fetch_inner(&selected, true);
    }

    fn start_model_fetch(&mut self, provider_id: &str) {
        self.start_model_fetch_inner(provider_id, true);
    }

    fn start_model_fetch_inner(&mut self, provider_id: &str, report_error: bool) {
        if self.model_factory.fetching.contains(provider_id) {
            return;
        }
        if let Some(custom) = self
            .config
            .custom_providers
            .iter()
            .find(|c| c.id == provider_id)
            .cloned()
        {
            let http = self.http.clone();
            let tx = self.model_fetch_tx.clone();
            let id = custom.id.clone();
            self.model_factory.fetching.insert(id.clone());
            self.model_factory.errors.remove(&id);
            self.rt.spawn(async move {
                let res = harness_core::models::fetch_custom_live_models(&http, &custom).await;
                let _ = tx.send((id, report_error, res));
            });
            return;
        }
        let Some(spec) = harness_core::models::provider(provider_id) else {
            return;
        };
        if !spec.live
            || (!spec.local
                && !matches!(spec.id, "openrouter" | "kilocode")
                && !harness_core::models::is_configured(spec))
        {
            return;
        }
        let http = self.http.clone();
        let id = provider_id.to_string();
        let tx = self.model_fetch_tx.clone();
        self.model_factory.fetching.insert(id.clone());
        self.model_factory.errors.remove(&id);
        self.rt.spawn(async move {
            let result = harness_core::models::fetch_live_models(&http, spec).await;
            let _ = tx.send((id, report_error, result));
        });
    }

    fn pump_model_fetch(&mut self, ctx: &egui::Context) {
        let mut updated = false;
        while let Ok((id, report_error, result)) = self.model_fetch_rx.try_recv() {
            updated = true;
            self.model_factory.fetching.remove(&id);
            match result {
                Ok(models) => {
                    let count = models.len();
                    self.model_factory.live.insert(id.clone(), models);
                    self.model_factory.errors.remove(&id);
                    if self.model_factory.open && self.model_factory.selected_provider == id {
                        self.status = Some(format!("{count} live models loaded from {id}"));
                    }
                }
                Err(e) => {
                    if report_error {
                        self.model_factory.errors.insert(id, e);
                    }
                }
            }
        }
        if updated {
            ctx.request_repaint();
        }
    }

    fn apply_model_factory(
        &mut self,
        action: ui::model_factory::ModelFactoryAction,
        ctx: &egui::Context,
    ) {
        match action {
            ui::model_factory::ModelFactoryAction::Select(model) => {
                self.select_model(&model.id, &model.family);
                self.model_factory.open = false;
            }
            ui::model_factory::ModelFactoryAction::UseManual { provider, id } => {
                let id = route_manual_model_id(&provider, &id);
                self.select_model(&id, &provider);
                self.model_factory.open = false;
            }
            ui::model_factory::ModelFactoryAction::Refresh(provider) => {
                self.start_model_fetch(&provider);
            }
            ui::model_factory::ModelFactoryAction::RefreshAllReady => {
                self.fetch_all_ready_models(true);
            }
            ui::model_factory::ModelFactoryAction::SaveProviderPlan {
                provider_id,
                api_key,
                base_url,
                api_key_env,
                base_url_env,
            } => {
                let mut err_msg = None;
                if !api_key.trim().is_empty() && !api_key_env.trim().is_empty() {
                    if let Err(e) = harness_core::keypool::upsert_single_key(
                        &api_key_env,
                        api_key.trim(),
                        None,
                    ) {
                        err_msg = Some(format!("could not save {api_key_env}: {e}"));
                    }
                }
                if err_msg.is_none() && !base_url_env.trim().is_empty() {
                    let trimmed_url = base_url.trim().trim_end_matches('/');
                    if let Err(e) = config::save_key_named(&base_url_env, trimmed_url) {
                        err_msg = Some(format!("could not save {base_url_env}: {e}"));
                    }
                }
                if let Some(e) = err_msg {
                    self.model_factory.errors.insert(provider_id, e);
                } else {
                    self.model_factory.setup_api_key.clear();
                    self.model_factory.errors.remove(&provider_id);
                    if !api_key_env.trim().is_empty() {
                        self.model_factory.load_pool_for_env(api_key_env.trim());
                    }
                    self.model_factory
                        .refresh_all_pool_summaries(&self.config.custom_providers);
                    // Refresh resolved base URL if the active model belongs to this provider.
                    if harness_core::models::provider_for_model(&self.config.model_id) == provider_id
                    {
                        self.config.base_url =
                            harness_core::provider::base_url_for(&self.config.model_id);
                        let _ = self.config.save();
                    }
                    self.status = Some(if api_key.trim().is_empty() {
                        format!("Saved endpoint for {provider_id}")
                    } else {
                        format!("Saved endpoint & credentials for {provider_id}")
                    });
                    self.start_model_fetch(&provider_id);
                }
            }
            ui::model_factory::ModelFactoryAction::SaveKeyPool {
                provider_id,
                api_key_env,
                base_url,
                base_url_env,
                slots,
            } => {
                let existing = harness_core::keypool::editable_slots_for_env(&api_key_env);
                let mut merged: Vec<harness_core::keypool::KeySlot> = slots
                    .iter()
                    .enumerate()
                    .map(|(i, edit)| {
                        let by_label = existing
                            .iter()
                            .find(|s| s.label.eq_ignore_ascii_case(edit.label.trim()))
                            .map(|s| s.key.as_str());
                        let prev = existing
                            .get(i)
                            .map(|s| s.key.as_str())
                            .or(by_label)
                            .unwrap_or("");
                        let next_key = if let Some(rep) = &edit.replacement_key {
                            rep.trim().to_string()
                        } else if edit.clear {
                            String::new()
                        } else {
                            prev.to_string()
                        };
                        harness_core::keypool::KeySlot {
                            label: edit.label.clone(),
                            key: next_key,
                            enabled: edit.enabled,
                        }
                    })
                    .collect();

                // Support bulk-pasting comma/newline-separated keys in one field by splitting across slots.
                let mut overflow: Vec<String> = Vec::new();
                for s in &mut merged {
                    if s.key.contains(',') || s.key.contains('\n') {
                        let mut parts: Vec<String> = s
                            .key
                            .split([',', '\n', '\r'])
                            .map(str::trim)
                            .filter(|p| !p.is_empty())
                            .map(str::to_string)
                            .collect();
                        if !parts.is_empty() {
                            s.key = parts.remove(0);
                            overflow.extend(parts);
                        }
                    }
                }
                for extra in overflow {
                    if merged.iter().any(|s| s.key.trim() == extra) {
                        continue;
                    }
                    if let Some(empty) = merged.iter_mut().find(|s| s.key.trim().is_empty()) {
                        empty.key = extra;
                        empty.enabled = true;
                    } else {
                        let idx = merged.len();
                        merged.push(harness_core::keypool::KeySlot {
                            label: harness_core::keypool::DEFAULT_ACCOUNT_SLOTS
                                .get(idx)
                                .copied()
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("Account #{}", idx + 1)),
                            key: extra,
                            enabled: true,
                        });
                    }
                }

                let mut err_msg = None;
                if !api_key_env.trim().is_empty() {
                    if let Err(e) = harness_core::keypool::save_slots_for_env(&api_key_env, &merged)
                    {
                        err_msg = Some(format!("could not save {api_key_env} pool: {e}"));
                    }
                }
                if err_msg.is_none() && !base_url_env.trim().is_empty() {
                    let trimmed_url = base_url.trim().trim_end_matches('/');
                    if let Err(e) = config::save_key_named(&base_url_env, trimmed_url) {
                        err_msg = Some(format!("could not save {base_url_env}: {e}"));
                    }
                }
                if let Some(e) = err_msg {
                    self.model_factory.errors.insert(provider_id, e);
                } else {
                    self.model_factory.errors.remove(&provider_id);
                    self.model_factory.load_pool_for_env(&api_key_env);
                    self.model_factory
                        .refresh_all_pool_summaries(&self.config.custom_providers);
                    if harness_core::models::provider_for_model(&self.config.model_id) == provider_id
                    {
                        self.config.base_url =
                            harness_core::provider::base_url_for(&self.config.model_id);
                        let _ = self.config.save();
                    }
                    let sum = harness_core::keypool::pool_summary_for_env(&api_key_env);
                    self.status = Some(format!(
                        "Saved {}/{} account key(s) for {} ({})",
                        sum.total_configured,
                        merged.len(),
                        provider_id,
                        api_key_env
                    ));
                    self.start_model_fetch(&provider_id);
                }
            }
            ui::model_factory::ModelFactoryAction::RotateKeyPool {
                provider_id,
                api_key_env,
            } => {
                if let Some(next_lbl) = harness_core::keypool::rotate_next(&api_key_env) {
                    self.model_factory.load_pool_for_env(&api_key_env);
                    self.model_factory
                        .refresh_all_pool_summaries(&self.config.custom_providers);
                    self.status = Some(format!(
                        "Switched {provider_id} ({api_key_env}) active account to {next_lbl}"
                    ));
                }
            }
            ui::model_factory::ModelFactoryAction::ClearKeyCooldowns {
                provider_id,
                api_key_env,
            } => {
                harness_core::keypool::clear_cooldowns(&api_key_env);
                self.model_factory.load_pool_for_env(&api_key_env);
                self.model_factory
                    .refresh_all_pool_summaries(&self.config.custom_providers);
                self.status = Some(format!(
                    "Cleared rate/daily cooldowns for {provider_id} ({api_key_env})"
                ));
            }
            ui::model_factory::ModelFactoryAction::SaveCustomProvider { provider, api_key } => {
                if !api_key.trim().is_empty() && !provider.api_key_env.trim().is_empty() {
                    if let Err(e) = harness_core::keypool::upsert_single_key(
                        &provider.api_key_env,
                        api_key.trim(),
                        None,
                    ) {
                        self.error = Some(format!("could not save custom provider key: {e}"));
                        ctx.request_repaint();
                        return;
                    }
                }
                self.config.custom_providers.retain(|c| c.id != provider.id);
                let id = provider.id.clone();
                let base_url = provider.base_url.clone();
                self.config.custom_providers.push(provider);
                harness_core::provider::set_custom_providers(self.config.custom_providers.clone());
                if let Err(e) = self.config.save() {
                    self.error = Some(format!("could not save config: {e}"));
                } else {
                    self.model_factory.selected_provider = id.clone();
                    self.model_factory.setup_base_url = base_url;
                    self.model_factory
                        .refresh_all_pool_summaries(&self.config.custom_providers);
                    self.status = Some(format!("Saved custom provider {id}"));
                    self.start_model_fetch(&id);
                }
            }
            ui::model_factory::ModelFactoryAction::DeleteCustomProvider(id) => {
                self.config.custom_providers.retain(|c| c.id != id);
                harness_core::provider::set_custom_providers(self.config.custom_providers.clone());
                self.model_factory.live.remove(&id);
                self.model_factory.selected_provider = "deepseek".to_string();
                self.model_factory
                    .sync_setup_fields("deepseek", &self.config.custom_providers);
                let _ = self.config.save();
                self.status = Some(format!("Removed custom provider {id}"));
            }
        }
        ctx.request_repaint();
    }

    fn select_model(&mut self, model_id: &str, _family: &str) {
        self.config.model_id = model_id.to_string();
        self.config.base_url = harness_core::provider::base_url_for(model_id);
        // Keep the legacy DeepSeek enum in step so older config paths agree.
        self.config.model = if model_id.contains("v4-pro") {
            ModelChoice::V4Pro
        } else {
            ModelChoice::Flash
        };
        self.model_factory.manual = model_id.to_string();
        self.status = None;
        self.error = None;
        if let Err(e) = self.config.save() {
            self.error = Some(format!("could not save the model choice: {e}"));
        }
    }

    // ---- voice ------------------------------------------------------------

    fn recording_secs(&self) -> Option<f32> {
        self.recorder.as_ref().map(|r| r.elapsed_secs())
    }

    fn toggle_mic(&mut self, ctx: &egui::Context) {
        match self.voice_status {
            ui::input::VoiceStatus::Idle => match harness_core::voice::Recorder::start() {
                Ok(recorder) => {
                    self.recorder = Some(recorder);
                    self.voice_status = ui::input::VoiceStatus::Recording;
                    self.error = None;
                }
                Err(e) => self.error = Some(format!("microphone: {e}")),
            },
            ui::input::VoiceStatus::Recording => {
                let Some(recorder) = self.recorder.take() else {
                    self.voice_status = ui::input::VoiceStatus::Idle;
                    return;
                };
                match recorder.stop() {
                    Ok(wav) => {
                        self.voice_status = ui::input::VoiceStatus::Transcribing;
                        self.status = Some("Transcribing…".into());
                        let http = self.http.clone();
                        let (tx, rx) = std_mpsc::channel();
                        self.stt_rx = Some(rx);
                        self.rt.spawn(async move {
                            let result = harness_core::voice::transcribe(&http, &wav)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tokio::fs::remove_file(&wav).await;
                            let _ = tx.send(result);
                        });
                    }
                    Err(e) => {
                        self.voice_status = ui::input::VoiceStatus::Idle;
                        self.error = Some(format!("recording: {e}"));
                    }
                }
            }
            ui::input::VoiceStatus::Transcribing => {}
        }
        ctx.request_repaint();
    }

    fn pump_voice(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.stt_rx.as_ref() {
            if let Ok(result) = rx.try_recv() {
                self.stt_rx = None;
                self.voice_status = ui::input::VoiceStatus::Idle;
                match result {
                    Ok(text) => {
                        if self
                            .draft
                            .chars()
                            .last()
                            .is_some_and(|c| !c.is_whitespace())
                        {
                            self.draft.push(' ');
                        }
                        self.draft.push_str(&text);
                        self.status = Some("Transcribed into the composer".into());
                        self.focus_composer = true;
                    }
                    Err(e) => self.error = Some(format!("speech to text: {e}")),
                }
            }
        }
        if let Some(rx) = self.voice_result_rx.as_ref() {
            if let Ok(result) = rx.try_recv() {
                self.voice_result_rx = None;
                self.speaking = false;
                match result {
                    Ok(()) => self.status = Some("Spoken".into()),
                    Err(e) => self.error = Some(format!("text to speech: {e}")),
                }
            }
        }
        if self.voice_status != ui::input::VoiceStatus::Idle || self.speaking {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn speak(&mut self, text: String, ctx: &egui::Context) {
        if text.trim().is_empty() || self.speaking {
            return;
        }
        self.speaking = true;
        self.status = Some("Generating speech…".into());
        let http = self.http.clone();
        let voice = self.config.tts_voice.clone();
        let (tx, rx) = std_mpsc::channel();
        self.voice_result_rx = Some(rx);
        self.rt.spawn(async move {
            let result = match harness_core::voice::synthesize(&http, &text, &voice).await {
                Ok(clip) => {
                    tokio::task::spawn_blocking(move || harness_core::voice::play_clip(&clip))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()))
                        .map(|_| ())
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(result);
        });
        ctx.request_repaint();
    }

    // ---- sending ----------------------------------------------------------

    fn send(&mut self, ctx: &egui::Context) {
        // A command is never sent to the model, and runs even while a turn is
        // streaming — `/stop` has to work precisely then.
        let line = self.draft.trim().to_string();
        if !line.is_empty() && commands::is_command_input(&line) {
            self.draft.clear();
            self.palette.open = false;
            self.run_command(ctx, &line);
            return;
        }
        if self.busy || !ui::input::is_sendable(&self.draft, self.attachments.len()) {
            return;
        }
        self.error = None;
        // Resolve provider key from the selected model_id, falling back to
        // the stored key. Makes the app model-agnostic, not DeepSeek-only.
        let resolved_key = if !self.config.model_id.trim().is_empty() {
            harness_core::provider::get_api_key_for_model(self.config.model_id.trim())
        } else {
            self.api_key.clone()
        };
        let Some(key) = resolved_key else {
            self.error = Some(
                "add an API key for your selected model in Settings (or set AURA_HOME / env vars)"
                    .into(),
            );
            self.view = View::Settings;
            return;
        };

        let base_url = if !self.config.model_id.trim().is_empty() {
            harness_core::provider::base_url_for(self.config.model_id.trim())
        } else {
            None
        };

        let mut text = self.draft.trim().to_string();
        let images = attach::image_parts(&self.attachments);
        if !images.is_empty() {
            let model_id = self.current_model_id();
            if !harness_core::models::supports_images(&model_id) {
                self.error = Some(format!(
                    "{model_id} can't read images — switch to a vision model in Model, or remove the image"
                ));
                return;
            }
        }
        if !self.attachments.is_empty() {
            text.push_str(&attach::render_into_prompt(&self.attachments));
        }

        let title = if self.draft.trim().is_empty() {
            attach::title_for(&self.attachments)
        } else {
            title_from(&self.draft)
        };
        let session = self
            .session
            .get_or_insert_with(|| Session::new(title.clone()));
        // A chat created with "+ New chat" starts as "New chat"; give it a
        // real title from the first prompt instead of leaving every session
        // indistinguishable in the sidebar.
        if session.header.title.trim().is_empty() || session.header.title == "New chat" {
            session.header.title = title;
        }
        // Reuse trailing identical user bubble when retrying after a failed turn.
        let same_trailing = session.messages.last().is_some_and(|m| {
            m.role == "user" && m.content.trim() == text.trim() && m.images == images
        });
        let work_prompt = text.clone();
        if same_trailing {
            if let Some(last) = session.messages.last_mut() {
                last.ts = Some(chrono::Utc::now());
            }
        } else {
            let mut turn = Message::user(text);
            turn.images = images;
            session.messages.push(turn);
        }

        self.draft.clear();
        self.attachments.clear();
        self.live.clear();
        self.live_steps.clear();
        self.cards.clear();
        self.error = None;

        // Build the request history while the session borrow is still live.
        // The folder note is rebuilt every send (not stored in the session) so
        // it follows the file tree's root.
        let project_dir = absolute_dir(&self.file_tree.root);
        let mut history = Vec::new();
        let combined_prompt = effective_system_prompt(
            &self.config.agent_preset,
            &self.config.system_prompt,
        );
        let system = system_message(&combined_prompt, &project_dir);
        if !system.is_empty() {
            history.push(Message::system(system));
        }
        history.extend(session.messages.iter().cloned());

        self.persist();

        let opts = ChatOptions {
            model: if self.config.model_id.trim().is_empty() {
                Some(self.model.into())
            } else {
                None
            },
            model_name: if self.config.model_id.trim().is_empty() {
                None
            } else {
                Some(self.config.model_id.trim().to_string())
            },
            base_url,
            effort: Some(self.effort.into()),
            ..Default::default()
        };

        let (appr_tx, appr_rx) = agent::approval_channel();
        self.ensure_mcp_for_work(&work_prompt, project_dir_is_usable(&project_dir).then_some(project_dir.as_path()));
        let mut registry = self.registry.clone();
        if project_dir_is_usable(&project_dir) {
            registry.set_cwd(&project_dir);
        }
        let subagent_cfg = harness_core::agent::SubagentConfig {
            default_model_id: self.config.subagent_default_model_id.trim().to_string(),
            profiles: self
                .config
                .agents
                .iter()
                .filter(|a| a.enabled)
                .map(|a| harness_core::agent::SubagentProfile {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    brief: a.brief.clone(),
                    model_id: a.model_id.clone(),
                })
                .collect(),
            depth: 0,
        };
        let input = LoopInput {
            http: self.http.clone(),
            api_key: key,
            history,
            opts,
            registry,
            mcp: Arc::clone(&self.mcp),
            approvals: appr_rx,
            subagent: Some(subagent_cfg),
        };

        let (tx, rx) = tokio::sync::mpsc::channel(256);
        self.rt.spawn(async move {
            let _ = agent::run(input, tx).await;
        });

        self.events = Some(rx);
        self.approvals = Some(appr_tx);
        self.busy = true;
        self.live.touch_thinking();
        self.focus_composer = true;
        ctx.request_repaint();
    }

    /// Run the crew on the task typed in the Members panel.
    ///
    /// Scratch work only: the session, the transcript and the composer draft are
    /// left exactly as they were, so a crew run never disturbs an open chat.
    fn run_swarm(&mut self, ctx: &egui::Context) {
        let task = self.crew_task.trim().to_string();
        if task.is_empty() {
            return;
        }
        let project_dir = absolute_dir(&self.file_tree.root);
        let combined_prompt = effective_system_prompt(
            &self.config.agent_preset,
            &self.config.system_prompt,
        );
        let base_system = system_message(&combined_prompt, &project_dir);

        let resolve_endpoint = |override_id: &str, fallback_id: &str| -> std::result::Result<(String, ChatOptions, String), String> {
            let chosen = if !override_id.trim().is_empty() {
                override_id.trim()
            } else if !fallback_id.trim().is_empty() {
                fallback_id.trim()
            } else {
                self.config.model_id.trim()
            };
            if chosen.is_empty() {
                let Some(ref k) = self.api_key else {
                    return Err("no API key configured for main model".into());
                };
                return Ok((
                    k.clone(),
                    ChatOptions {
                        model: Some(self.model.into()),
                        effort: Some(self.effort.into()),
                        ..Default::default()
                    },
                    format!("{:?}", self.model),
                ));
            }
            let key = harness_core::provider::get_api_key_for_model(chosen)
                .or_else(|| {
                    if chosen == self.config.model_id.trim() {
                        self.api_key.clone()
                    } else {
                        None
                    }
                })
                .ok_or_else(|| format!("no API key configured for model {chosen}"))?;
            let base_url = harness_core::provider::base_url_for(chosen);
            let opts = ChatOptions {
                model: None,
                model_name: Some(chosen.to_string()),
                base_url,
                effort: Some(self.effort.into()),
                ..Default::default()
            };
            Ok((key, opts, harness_core::models::display_name(chosen)))
        };

        let (lead_key, lead_opts, lead_label) =
            match resolve_endpoint(&self.config.lead_model_id, "") {
                Ok(v) => v,
                Err(msg) => {
                    self.error = Some(msg);
                    self.view = View::Settings;
                    return;
                }
            };

        let mut roster = vec![ui::members::Member::with_id(
            "lead",
            "Lead",
            ui::members::CREW[0].1,
            &lead_label,
        )];
        let mut specs = Vec::new();
        for a in self.config.agents.iter().filter(|a| a.enabled) {
            let sub_fallback = self.config.subagent_default_model_id.trim();
            let resolved = resolve_endpoint(&a.model_id, sub_fallback);
            let label = resolved
                .as_ref()
                .map(|(_, _, l)| l.clone())
                .unwrap_or_else(|_| "unconfigured".into());
            roster.push(ui::members::Member::with_id(&a.id, &a.name, &a.brief, &label));
            specs.push(CrewMemberSpec {
                id: a.id.clone(),
                brief: a.brief.clone(),
                resolved,
            });
        }
        if specs.is_empty() {
            self.error = Some("enable at least one subagent in the Agents panel".into());
            return;
        }

        // Full tool access for the whole crew.
        self.ensure_mcp_for_work(&task, project_dir_is_usable(&project_dir).then_some(project_dir.as_path()));
        let mut registry = self.registry.clone();
        registry.set_auto_approve(true);
        if project_dir_is_usable(&project_dir) {
            registry.set_cwd(&project_dir);
        }

        let crew = Crew {
            http: self.http.clone(),
            lead_key,
            lead_opts,
            subagents: specs,
            registry,
            mcp: Arc::clone(&self.mcp),
            base_system,
            task,
            standing: ui::members::load_standings(),
        };

        self.error = None;
        let (tx, rx) = tokio::sync::mpsc::channel(256);
        self.swarm.start_with_roster(rx, roster);
        self.rt.spawn(orchestrate(crew, tx));
        ctx.request_repaint();
    }

    /// Poll the crew, and keep repainting while the orchestration is live.
    fn drain_swarm(&mut self, ctx: &egui::Context) {
        if self.swarm.drain() {
            ctx.request_repaint();
        }
    }

    /// Abort the in-flight turn: dropping the channels unwinds the agent loop.
    /// Whatever has already streamed is saved as a partial assistant message
    /// in the conversation it belongs to — stopping should not erase the work.
    fn stop(&mut self) {
        if let Some(partial) = partial_assistant_message(&self.live) {
            if let Some(session) = self.session.as_mut() {
                session.messages.push(partial);
            }
        }
        self.events = None;
        self.approvals = None;
        self.busy = false;
        self.focus_composer = true;
        self.live.clear();
        self.persist();
    }

    // ---- event pump -------------------------------------------------------

    fn drain_events(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut batch = Vec::new();

        // Collect first so the receiver borrow ends before we touch `self`.
        if let Some(rx) = self.events.as_mut() {
            loop {
                match rx.try_recv() {
                    Ok(event) => batch.push(event),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            ctx.request_repaint();
        }

        for event in batch {
            self.apply_event(event);
        }
        if finished {
            self.events = None;
            self.approvals = None;
            self.busy = false;
            self.live.freeze_reasoning_clock();
            self.persist();
        }
        if let Some(text) = self.pending_speak.take() {
            self.speak(text, ctx);
        }
    }

    fn apply_event(&mut self, event: LoopEvent) {
        match event {
            LoopEvent::Reasoning(text) => {
                self.live.touch_reasoning();
                self.live.reasoning.push_str(&text);
            }
            LoopEvent::Content(text) => self.live.content.push_str(&text),
            LoopEvent::ToolRequested {
                call_id,
                name,
                summary,
                needs_approval,
            } => {
                self.cards
                    .push(ToolCard::new(call_id, name, summary, needs_approval));
            }
            LoopEvent::ToolFinished {
                call_id,
                name,
                output,
                is_error,
            } => {
                let shown = agent::truncate_for_display(&output, 4000);
                if let Some(card) = self.cards.iter_mut().find(|c| c.call_id == call_id) {
                    card.output = Some(shown);
                    card.is_error = is_error;
                } else {
                    let mut card = ToolCard::new(call_id.clone(), name, String::new(), false);
                    card.output = Some(shown);
                    card.is_error = is_error;
                    self.cards.push(card);
                }
                // Mirror the tool result into the transcript so the next
                // request carries the full call/result pair.
                if let Some(session) = self.session.as_mut() {
                    session.messages.push(Message::tool_result(call_id, output));
                }
                self.persist();
            }
            LoopEvent::TurnComplete(message) => {
                if self.speak_replies && !message.content.trim().is_empty() {
                    self.pending_speak = Some(message.content.clone());
                }
                if let Some(session) = self.session.as_mut() {
                    session.messages.push(message);
                }
                self.live.clear();
                if self.busy {
                    self.live.touch_thinking();
                }
                self.persist();
            }
            LoopEvent::StepsUpdated(steps) => {
                self.live_steps = steps;
            }
            LoopEvent::Subagent(progress) => {
                if let Some(existing) = self
                    .chat_subagents
                    .iter_mut()
                    .find(|s| s.call_id == progress.call_id)
                {
                    *existing = progress;
                } else {
                    self.chat_subagents.push(progress);
                }
            }
            LoopEvent::KeyRotated(notice) => {
                self.status = Some(notice);
                self.model_factory
                    .refresh_all_pool_summaries(&self.config.custom_providers);
            }
            LoopEvent::Finished { .. } => {
                self.busy = false;
                self.live.freeze_reasoning_clock();
            }
            LoopEvent::Failed(message) => {
                self.error = Some(message);
                self.busy = false;
            }
        }
    }

    fn decide(&mut self, call_id: &str, decision: Approval) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.call_id == call_id) {
            card.decision = Some(decision.clone());
        }
        if let Some(tx) = self.approvals.as_mut() {
            let _ = tx.try_send(decision);
        }
    }

    // ---- settings actions -------------------------------------------------

    fn apply_settings(&mut self, action: SettingsAction, ctx: &egui::Context) {
        match action {
            SettingsAction::SaveKey(key) => {
                let trimmed = key.trim().to_string();
                if trimmed.is_empty() {
                    self.error = Some("the API key is empty".into());
                } else {
                    match config::store_api_key(&trimmed) {
                        Ok(()) => {
                            self.api_key = Some(trimmed.clone());
                            self.key_input = trimmed;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(format!("could not save key: {e}")),
                    }
                }
            }
            SettingsAction::SaveConfig => {
                self.registry.set_auto_approve(self.config.auto_approve);
                let wanted_root = if self.config.project_root.trim().is_empty() {
                    std::path::PathBuf::from(".")
                } else {
                    std::path::PathBuf::from(self.config.project_root.trim())
                };
                if wanted_root.is_dir() && wanted_root != self.file_tree.root {
                    self.file_tree = ui::filetree::FileTreeState::new(wanted_root.clone())
                        .with_hidden(self.config.show_hidden_files);
                    self.preview.force_rescan(&wanted_root);
                }
                if let Err(e) = self.config.save() {
                    self.error = Some(format!("could not save settings: {e}"));
                } else {
                    self.status = Some("Settings saved".into());
                }
            }
            SettingsAction::SavePlugins => {
                if let Err(e) = self.plugins.save() {
                    self.error = Some(format!("could not save plugins: {e}"));
                }
                self.reconnect();
            }
            SettingsAction::OpenModelFactory => self.open_model_factory(),
            SettingsAction::OpenFreeProviders => {
                self.model_factory
                    .open_free_pools(&self.config.custom_providers);
                self.fetch_all_ready_models(true);
                self.start_model_fetch("kilocode");
            }
            SettingsAction::OpenAddProvider => {
                self.open_model_factory();
                self.model_factory.adding_custom = true;
            }
            SettingsAction::OpenAgents => {
                self.right_panel = true;
                self.right_tab = RightTab::Members;
                self.view = View::Chat;
            }
            SettingsAction::OpenBrowser => self.show_browser = true,
            SettingsAction::ImportAuraMcp => self.import_aura_mcp(),
            SettingsAction::DisableFailing => self.disable_failing_mcp(),
            SettingsAction::RemoveServer(name) => {
                self.plugins.mcp.remove(&name);
                if let Err(e) = self.plugins.save() {
                    self.error = Some(format!("could not save plugins: {e}"));
                }
                self.refresh_available();
                self.reconnect();
            }
            SettingsAction::Reconnect => self.reconnect(),
            SettingsAction::Close => self.view = View::Chat,
        }
        ctx.request_repaint();
    }

    fn handle_sidebar(&mut self, action: SidebarAction) {
        match action {
            // Choosing a conversation means you want to read it, so leave
            // Settings rather than making you close it first.
            SidebarAction::NewSession => {
                self.new_session();
                self.view = View::Chat;
                self.focus_composer = true;
            }
            SidebarAction::Open(id) => {
                self.open_session(&id);
                self.view = View::Chat;
                self.focus_composer = true;
            }
            SidebarAction::Delete(id) => self.delete_session(&id),
            SidebarAction::RenameRequest(id) => {
                self.rename_buf = self
                    .sessions
                    .iter()
                    .find(|h| h.id == id)
                    .map(|h| h.title.clone())
                    .unwrap_or_default();
                self.renaming = Some(id);
            }
            SidebarAction::OpenSettings => self.view = View::Settings,
            SidebarAction::OpenPlugins => {
                self.right_panel = true;
                self.right_tab = RightTab::Plugins;
            }
            SidebarAction::Theme(choice) => {
                // Leave `applied_theme` untouched so `layout` sees the diff
                // and calls `theme::apply(ctx, choice)` immediately.
                self.config.theme = choice;
                if let Err(e) = self.config.save() {
                    self.error = Some(format!("could not save settings: {e}"));
                }
            }
        }
    }

    /// Drop one attachment. The composer only offers rows that exist, but a
    /// stale index must never panic the frame.
    fn remove_attachment(&mut self, i: usize) {
        if i < self.attachments.len() {
            self.attachments.remove(i);
        }
        if !self.attachments.iter().any(|a| a.is_image()) {
            if let Some(err) = &self.error {
                if err.contains("can't read images") {
                    self.error = None;
                }
            }
        }
    }

    /// The model id the next send will use, after config override.
    fn current_model_id(&self) -> String {
        if self.config.model_id.trim().is_empty() {
            match self.model {
                ModelChoice::Flash => "deepseek-flash".to_string(),
                ModelChoice::V4Pro => "deepseek-v4-pro".to_string(),
            }
        } else {
            self.config.model_id.trim().to_string()
        }
    }

    /// Pick text or image files and read them as prompt context.
    ///
    /// `rfd` is built with the tokio backend, so the dialog must run on the
    /// app's tokio runtime. The synchronous `FileDialog::pick_files()` blocks
    /// on pollster without a reactor and panics — which the old
    /// `catch_unwind` turned into a silent no-op.
    fn attach_files(&mut self) {
        let picked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.rt.block_on(async {
                rfd::AsyncFileDialog::new()
                    .set_title("Attach text or images")
                    .pick_files()
                    .await
            })
        }));
        let handles = match picked {
            Ok(Some(handles)) => handles,
            Ok(None) => return,
            Err(_) => {
                self.error = Some("file dialog failed to open (desktop portal error)".into());
                return;
            }
        };
        let paths: Vec<std::path::PathBuf> =
            handles.iter().map(|h| h.path().to_path_buf()).collect();
        self.add_attachments(paths);
    }

    /// Read a batch of picked or dropped paths into the composer, skipping
    /// duplicates and reporting every rejection.
    pub(crate) fn add_attachments(&mut self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let mut added = 0usize;
        let mut errors = Vec::new();
        for path in paths {
            let display = path.display().to_string();
            if self.attachments.iter().any(|a| a.path == display) {
                continue;
            }
            match attach::read_attachment(&path) {
                Ok(a) => {
                    self.attachments.push(a);
                    added += 1;
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        if errors.is_empty() {
            self.error = None;
            if added > 0 {
                self.status = Some(format!(
                    "attached {added} file{}",
                    if added == 1 { "" } else { "s" }
                ));
            }
        } else {
            self.status = None;
            self.error = Some(errors.join(" · "));
        }
    }

    /// Files dropped anywhere on the window join the composer.
    pub(crate) fn absorb_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if self.view != View::Chat {
            self.view = View::Chat;
        }
        self.add_attachments(dropped);
    }
}

#[derive(Clone)]
struct CrewMemberSpec {
    id: String,
    brief: String,
    resolved: std::result::Result<(String, ChatOptions, String), String>,
}

/// The crew's shared plumbing, cloned once per agent turn.
#[derive(Clone)]
struct Crew {
    http: reqwest::Client,
    lead_key: String,
    lead_opts: ChatOptions,
    subagents: Vec<CrewMemberSpec>,
    registry: ToolRegistry,
    mcp: Arc<Mutex<BTreeMap<String, McpConnection>>>,
    base_system: String,
    task: String,
    /// Reward records as they stood when this run started.
    standing: ui::members::Standings,
}

impl Crew {
    /// One agent turn, streamed to the panel as member `who`. Returns the answer.
    async fn turn(
        &self,
        who: usize,
        key: String,
        opts: ChatOptions,
        system: String,
        user: String,
        tx: &tokio::sync::mpsc::Sender<ui::members::CrewEvent>,
    ) -> String {
        let (appr_tx, appr_rx) = agent::approval_channel();
        drop(appr_tx);
        let input = LoopInput {
            http: self.http.clone(),
            api_key: key,
            history: vec![Message::system(system), Message::user(user)],
            opts,
            registry: self.registry.clone(),
            mcp: Arc::clone(&self.mcp),
            approvals: appr_rx,
            subagent: None,
        };
        let (loop_tx, mut loop_rx) = tokio::sync::mpsc::channel::<LoopEvent>(256);
        let handle = tokio::spawn(async move {
            let _ = agent::run(input, loop_tx).await;
        });

        let mut answer = String::new();
        while let Some(event) = loop_rx.recv().await {
            if let LoopEvent::Content(text) = &event {
                answer.push_str(text);
            }
            if !emit(tx, ui::members::CrewEvent::Member(who, event)).await {
                break;
            }
        }
        handle.abort();
        answer
    }
}

/// Send to the panel, and report whether it is still there. False means Stop was
/// pressed or the app closed, and the orchestration should unwind.
async fn emit(
    tx: &tokio::sync::mpsc::Sender<ui::members::CrewEvent>,
    event: ui::members::CrewEvent,
) -> bool {
    tx.send(event).await.is_ok()
}

/// Plan, dispatch, run and review one crew task using each member's configured model.
async fn orchestrate(crew: Crew, tx: tokio::sync::mpsc::Sender<ui::members::CrewEvent>) {
    use ui::members::{CrewEvent, Phase};

    if !emit(&tx, CrewEvent::Phase(Phase::Planning)).await {
        return;
    }
    let analyst_pairs: Vec<(String, String)> = crew
        .subagents
        .iter()
        .map(|s| (s.id.clone(), s.brief.clone()))
        .collect();
    let analyst_ids: Vec<String> = crew.subagents.iter().map(|s| s.id.clone()).collect();

    let plan = crew
        .turn(
            0,
            crew.lead_key.clone(),
            crew.lead_opts.clone(),
            ui::members::plan_prompt_for(&crew.base_system, &analyst_pairs),
            crew.task.clone(),
            &tx,
        )
        .await;
    let jobs = ui::members::parse_plan_for(&plan, &analyst_ids);

    if !emit(&tx, CrewEvent::Phase(Phase::Dispatched)).await {
        return;
    }
    let mut dispatched = tokio::task::JoinSet::new();
    for (i, sub) in crew.subagents.iter().enumerate() {
        let who = i + 1;
        let job = jobs
            .get(&sub.id)
            .cloned()
            .unwrap_or_else(|| "Answer the overall task from your own role.".to_string());
        if !emit(&tx, CrewEvent::Assign(who, job.clone())).await {
            return;
        }
        let system = ui::members::subagent_prompt(&crew.base_system, &sub.id, &sub.brief, &crew.standing);
        let user = format!(
            "Overall task: {}\n\nYour job from the orchestrator: {}",
            crew.task, job
        );
        let (crew, tx, sub) = (crew.clone(), tx.clone(), sub.clone());
        dispatched.spawn(async move {
            match sub.resolved {
                Ok((key, opts, _)) => (who, crew.turn(who, key, opts, system, user, &tx).await),
                Err(msg) => {
                    let _ = emit(&tx, CrewEvent::Member(who, LoopEvent::Failed(msg.clone()))).await;
                    (who, format!("[error: {msg}]"))
                }
            }
        });
    }

    let mut reports = Vec::new();
    while let Some(done) = dispatched.join_next().await {
        if let Ok((who, answer)) = done {
            reports.push((who, answer));
        }
    }
    reports.sort_by_key(|(who, _)| *who);

    if !emit(&tx, CrewEvent::Phase(Phase::Reviewing)).await {
        return;
    }
    let report = reports
        .iter()
        .map(|(who, answer)| {
            let role = crew
                .subagents
                .get(*who - 1)
                .map(|s| s.id.as_str())
                .unwrap_or("subagent");
            format!("## {role}\n{answer}")
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let review = crew
        .turn(
            0,
            crew.lead_key.clone(),
            crew.lead_opts.clone(),
            ui::members::review_prompt_for(&crew.base_system, &analyst_ids),
            format!("Task: {}\n\n{}", crew.task, report),
            &tx,
        )
        .await;

    let (scores, _) = ui::members::parse_review_for(&review, &analyst_ids);
    for (role, score, reason) in &scores {
        let Some(who) = crew
            .subagents
            .iter()
            .position(|s| &s.id == role)
            .map(|i| i + 1)
        else {
            continue;
        };
        let _ = emit(&tx, CrewEvent::Score(who, *score, reason.clone())).await;
    }
    ui::members::record(&scores);
    let _ = emit(&tx, CrewEvent::Phase(Phase::Done)).await;
}

/// The project folder as an absolute path (the file tree starts at "." when none is set).
fn absolute_dir(root: &std::path::Path) -> std::path::PathBuf {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf())
}

/// False for a saved project_root that has since been deleted or moved: the
/// tools then keep the process's own folder rather than fail every shell call.
fn project_dir_is_usable(dir: &std::path::Path) -> bool {
    dir.is_dir()
}

const BASE_SYSTEM: &str = "\
Execute tasks thoroughly using the autonomous engineering loop:
1. For non-trivial multi-step work, maintain a live plan with `update_steps`.
2. Batch independent `read_file`, `grep`, `glob`, and `list_files` calls in parallel, and delegate deep multi-file investigation or isolated checks to `spawn_subagent`.
3. Verify every edit with tests, builds, or direct file inspection before reporting completion. Only state paths, symbols, and outputs actually observed.
Never end your turn with an empty response after calling tools.";

pub(crate) fn effective_system_prompt(preset: &str, custom: &str) -> String {
    let addon = match preset.trim() {
        "tight" => "Mode: Tight & Direct — keep responses crisp, skip filler, report exact file/line results.",
        "research" => "Mode: Research & Audit — use spawn_subagent and parallel grep/read_file extensively before concluding; cite exact evidence.",
        _ => "",
    };
    let custom = custom.trim();
    match (addon.is_empty(), custom.is_empty()) {
        (true, true) => String::new(),
        (false, true) => addon.to_string(),
        (true, false) => custom.to_string(),
        (false, false) => format!("{addon}\n\n{custom}"),
    }
}

/// The user's system prompt plus where the tools run, so the model does not
/// spend tool rounds exploring to find the project.
pub(crate) fn system_message(prompt: &str, root: &std::path::Path) -> String {
    if !project_dir_is_usable(root) {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return BASE_SYSTEM.to_string();
        }
        return trimmed.to_string();
    }
    let note = format!(
        "{}\n\nWorking directory: {}. The shell starts there and relative file paths resolve against it. \
         A website's entry page should be index.html in that folder (or in dist/, out/ or \
         public/) so the Preview tab can show it.\n\n\
         Important instruction: When you use tools, after they execute you MUST always provide a \
         final response summarizing the outcome or answering the user directly. Never end your turn \
         with an empty response.",
        BASE_SYSTEM,
        absolute_dir(root).display()
    );
    match prompt.trim() {
        "" => note,
        p => format!("{p}\n\n{note}"),
    }
}

/// Turn the live streaming buffers into an assistant message, if anything has
/// arrived. Used when the user stops a turn or starts another chat.
pub(crate) fn partial_assistant_message(live: &LiveTurn) -> Option<Message> {
    if live.content.trim().is_empty() && live.reasoning.trim().is_empty() {
        return None;
    }
    let mut message = Message::user("");
    message.role = "assistant".into();
    message.content = live.content.clone();
    message.reasoning_content = live.reasoning.clone();
    Some(message)
}

/// Give legacy chats a real title from their first user message.
fn repair_untitled_sessions() {
    let Ok(headers) = Session::list_all() else {
        return;
    };
    for header in headers {
        let title = header.title.trim();
        if !title.is_empty() && title != "New chat" {
            continue;
        }
        let path = sessions_dir().join(format!("{}.jsonl", header.id));
        let Ok(mut session) = Session::load(&path) else {
            continue;
        };
        let Some(first) = session
            .messages
            .iter()
            .find(|m| m.role == "user" && !m.content.trim().is_empty())
        else {
            continue;
        };
        let title = title_from(&first.content);
        if title != "New chat" {
            session.header.title = title;
            let _ = session.save();
        }
    }
}

/// Give a hand-typed model id the routing prefix its provider expects,
/// unless it already carries one that routes to the same family.
fn route_manual_model_id(provider: &str, id: &str) -> String {
    if let Some(custom) = harness_core::provider::custom_providers()
        .into_iter()
        .find(|c| c.id == provider)
    {
        let prefix = if custom.prefix.trim().is_empty() {
            format!("{}/", custom.id.trim())
        } else {
            let t = custom.prefix.trim();
            if t.ends_with('/') {
                t.to_string()
            } else {
                format!("{t}/")
            }
        };
        return if id.starts_with(&prefix) {
            id.to_string()
        } else {
            format!("{prefix}{id}")
        };
    }
    let Some(spec) = harness_core::models::provider(provider) else {
        return id.to_string();
    };
    if spec.prefix.is_empty() || id.starts_with(spec.prefix) {
        return id.to_string();
    }
    if harness_core::provider::provider_family(id) == provider {
        return id.to_string();
    }
    format!("{}{}", spec.prefix, id)
}

/// A session title drawn from the first user message.
pub(crate) fn title_from(text: &str) -> String {
    let first_line = text.lines().next().unwrap_or("").trim();
    let mut title: String = first_line.chars().take(48).collect();
    if first_line.chars().count() > 48 {
        title.push('…');
    }
    if title.is_empty() {
        "New chat".to_string()
    } else {
        title
    }
}

pub(crate) fn key_is_set(key: &str) -> bool {
    !key.trim().is_empty()
}

/// Decode the Aura mark from the real artwork, once.
pub(crate) fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../../../assets/mark.png");
    let image = egui_extras::image::load_image_bytes(bytes).ok()?;
    Some(ctx.load_texture("aura-mark", image, egui::TextureOptions::LINEAR))
}

/// Decode an image and make a GPU texture, with hard limits.
///
/// A raw photo (6000x4000) overflowed the wgpu texture budget and took the
/// whole app down, so we downscale first and refuse absurd sizes instead of
/// panicking inside eframe.
const BG_MAX_EDGE: u32 = 2048;
const BG_MAX_PIXELS: u64 = 4_000_000;

/// Resolve a possibly-relative path. A relative path is taken against $HOME so
/// "./Pictures/x.png" works no matter where the process was launched from.
fn resolve_path(path: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(path);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let mut base = std::path::PathBuf::from(home);
    // Strip a leading "./" so joining is a no-op for bare relative names.
    if let Ok(stripped) = p.strip_prefix("./") {
        base = base.join(stripped);
    } else if let Ok(stripped) = p.strip_prefix("~/") {
        base = base.join(stripped);
    } else if path.starts_with('~') {
        // "~/Pictures/x.png" — expand the tilde against $HOME.
        let rest = path.trim_start_matches('~').trim_start_matches('/');
        base = base.join(rest);
    } else {
        base = base.join(p);
    }
    base
}

fn load_img_texture(ctx: &egui::Context, path: &str) -> Result<egui::TextureHandle, String> {
    let resolved = resolve_path(path);
    let path = &resolved;
    // egui asserts (debug) / the GPU rejects textures past the device limit.
    let max_edge = ctx
        .input(|i| i.max_texture_side)
        .min(BG_MAX_EDGE as usize)
        .max(64) as u32;
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (w, h) = (img.width(), img.height());
    let pixels = w as u64 * h as u64;
    if w == 0 || h == 0 {
        return Err(format!("{}: empty image", path.display()));
    }
    if pixels > BG_MAX_PIXELS * 4 {
        return Err(format!(
            "{}: {w}x{h} is too large for a background (limit {} px)",
            path.display(),
            BG_MAX_PIXELS * 4
        ));
    }
    let rgba = if w > max_edge || h > max_edge {
        let scale = (max_edge as f64 / w.max(h) as f64).min(1.0);
        let nw = ((w as f64 * scale) as u32).max(1);
        let nh = ((h as f64 * scale) as u32).max(1);
        img.resize(nw, nh, image::imageops::FilterType::Triangle)
            .to_rgba8()
    } else {
        img.to_rgba8()
    };
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    // A GPU that refuses the allocation must not take the window down.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ctx.load_texture("aura-bg", color, egui::TextureOptions::LINEAR)
    }))
    .map_err(|_| {
        format!(
            "{}: GPU refused a {}x{} texture",
            path.display(),
            size[0],
            size[1]
        )
    })
}

fn window_icon() -> egui::IconData {
    egui::IconData {
        rgba: ICON_RGBA.to_vec(),
        width: 64,
        height: 64,
    }
}

pub fn run_standalone() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([1024.0, 680.0])
            // Stable Wayland app_id so the desktop can target the window
            // (sway floats it here instead of tiling it full-screen).
            .with_app_id("aura-harness")
            .with_title("AURA harness")
            .with_icon(window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Aura Harness",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_first_line() {
        assert_eq!(title_from("hello there\nsecond"), "hello there");
        assert_eq!(title_from("   "), "New chat");
        let long = "x".repeat(60);
        let t = title_from(&long);
        assert!(t.ends_with('…'));
        assert_eq!(t.chars().count(), 49);
    }

    #[test]
    fn stopping_keeps_the_partial_answer() {
        let mut live = LiveTurn::default();
        assert!(partial_assistant_message(&live).is_none());

        live.reasoning.push_str("thinking");
        live.content.push_str("half an answer");
        let message = partial_assistant_message(&live).expect("partial answer");
        assert_eq!(message.role, "assistant");
        assert_eq!(message.content, "half an answer");
        assert_eq!(message.reasoning_content, "thinking");
    }

    #[test]
    fn manual_model_ids_are_prefixed_for_their_provider() {
        assert_eq!(
            route_manual_model_id("openrouter", "anthropic/claude-3.5-sonnet"),
            "openrouter/anthropic/claude-3.5-sonnet"
        );
        assert_eq!(
            route_manual_model_id("openrouter", "openrouter/anthropic/claude-3.5-sonnet"),
            "openrouter/anthropic/claude-3.5-sonnet"
        );
        assert_eq!(
            route_manual_model_id("opencode", "go-anthropic/claude-opus-5"),
            "go-anthropic/claude-opus-5"
        );
        assert_eq!(
            route_manual_model_id("fpt", "DeepSeek-V4-Flash"),
            "fpt/DeepSeek-V4-Flash"
        );
        assert_eq!(
            route_manual_model_id("deepseek", "deepseek-flash"),
            "deepseek-flash"
        );
    }

    #[test]
    fn system_message_names_the_project_folder() {
        let dir = std::env::temp_dir();
        let abs = dir.canonicalize().unwrap();
        let abs = abs.to_str().unwrap();

        let with_prompt = system_message("  be brief ", &dir);
        assert!(with_prompt.starts_with("be brief"), "{with_prompt}");
        assert!(with_prompt.contains(abs), "{with_prompt}");
        assert!(with_prompt.contains("index.html"), "{with_prompt}");

        // No user prompt: the built-in base instruction + folder note go out.
        let bare = system_message("", &dir);
        assert!(bare.starts_with(BASE_SYSTEM), "{bare}");
        assert!(bare.contains("Working directory:"), "{bare}");

        // The empty-project-root default "." must become a real path the model can use.
        let dot = system_message("", std::path::Path::new("."));
        assert!(!dot.contains("directory: ."), "{dot}");
    }

    #[test]
    fn a_missing_project_folder_is_not_announced() {
        let gone = std::env::temp_dir().join("aura-harness-no-such-folder");
        // A stale saved project_root must not be promised to the model as the working directory.
        assert_eq!(system_message("be brief", &gone), "be brief");
        assert_eq!(system_message("", &gone), BASE_SYSTEM);
        assert!(!project_dir_is_usable(&gone));
        assert!(project_dir_is_usable(&std::env::temp_dir()));
    }

    #[test]
    fn key_detection_ignores_whitespace() {
        assert!(!key_is_set("   "));
        assert!(key_is_set("sk-abc"));
    }

    #[test]
    fn relative_background_paths_resolve_against_home() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            resolve_path("./Pictures/x.png"),
            std::path::PathBuf::from(&home).join("Pictures/x.png")
        );
        assert_eq!(
            resolve_path("~/Pictures/y.png"),
            std::path::PathBuf::from(&home).join("Pictures/y.png")
        );
        assert_eq!(
            resolve_path("/abs/z.png"),
            std::path::PathBuf::from("/abs/z.png")
        );
        assert_eq!(
            resolve_path("wallpaper.png"),
            std::path::PathBuf::from(&home).join("wallpaper.png")
        );
    }

    #[test]
    fn embedded_icon_is_64x64_rgba() {
        assert_eq!(ICON_RGBA.len(), 64 * 64 * 4);
    }

    #[test]
    fn background_image_is_downscaled_and_failures_are_errors() {
        let dir = std::env::temp_dir().join("aura-bg-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // A photo-sized image used to blow the wgpu texture budget and kill
        // the app; it must come back downscaled instead.
        let big = dir.join("big.png");
        let mut img = image::RgbaImage::new(4000, 3000);
        img.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
        img.save(&big).unwrap();

        let ctx = egui::Context::default();
        let tex = load_img_texture(&ctx, big.to_str().unwrap()).expect("big png loads");
        let [w, h] = tex.size();
        assert!(
            w as u32 <= BG_MAX_EDGE && h as u32 <= BG_MAX_EDGE,
            "{w}x{h}"
        );
        assert_eq!([w, h], tex.size(), "texture matches the requested size");

        // Absurd input is refused, not fatal.
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"definitely not an image").unwrap();
        assert!(load_img_texture(&ctx, bad.to_str().unwrap()).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
