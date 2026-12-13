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
    Memory,
    Skills,
    Cron,
    Channels,
    Images,
    Settings,
}

/// Live state for a chat session running concurrently in the background while
/// the user switches to another conversation.
pub(crate) struct BackgroundTurn {
    pub(crate) session: Session,
    pub(crate) live: LiveTurn,
    pub(crate) live_steps: Vec<harness_core::agent::AgentStep>,
    pub(crate) chat_subagents: Vec<harness_core::agent::SubagentProgress>,
    pub(crate) cards: Vec<ToolCard>,
    pub(crate) busy: bool,
    pub(crate) events: Option<tokio::sync::mpsc::Receiver<LoopEvent>>,
    pub(crate) approvals: Option<tokio::sync::mpsc::Sender<Approval>>,
    pub(crate) error: Option<String>,
    pub(crate) unread: bool,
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
    pub(crate) cli_sessions: Vec<harness_core::session::CliSessionHeader>,
    pub(crate) source_filter: ui::sidebar::SessionSourceFilter,
    pub(crate) session: Option<Session>,
    /// Concurrent chat sessions executing in the background (keyed by session id).
    pub(crate) bg_turns: BTreeMap<String, BackgroundTurn>,
    /// Native unlimited AGENTMEM / Mnemai + AURA.md Memory Studio.
    pub(crate) memory_studio: ui::memory::MemoryStudioState,
    /// Cross-agent Reusable Skills Studio (~/.agents, ~/.aura, Project, ~/.hermes).
    pub(crate) skills_studio: ui::skills::SkillsStudioState,
    /// Visual Cron & Automations Studio (Track 4).
    pub(crate) cron_studio: ui::cron::CronStudioState,
    pub(crate) cron_tx: std_mpsc::Sender<harness_core::cron::AutomationRunOutcome>,
    pub(crate) cron_rx: std_mpsc::Receiver<harness_core::cron::AutomationRunOutcome>,
    pub(crate) last_cron_tick: std::time::Instant,
    /// Unified Channels Hub (Track 4).
    pub(crate) channels_hub: ui::channels::ChannelsHubState,
    pub(crate) channel_probe_tx: std_mpsc::Sender<harness_core::channels::ChannelProbeResult>,
    pub(crate) channel_probe_rx: std_mpsc::Receiver<harness_core::channels::ChannelProbeResult>,
    pub(crate) channel_send_tx: std_mpsc::Sender<harness_core::channels::ChannelSendResult>,
    pub(crate) channel_send_rx: std_mpsc::Receiver<harness_core::channels::ChannelSendResult>,
    /// Built-In Image Generation & Editing Studio (Track 5).
    pub(crate) image_studio: ui::images::ImageStudioState,
    pub(crate) image_gen_tx: std_mpsc::Sender<Result<harness_core::images::GeneratedImageRecord, String>>,
    pub(crate) image_gen_rx: std_mpsc::Receiver<Result<harness_core::images::GeneratedImageRecord, String>>,
    pub(crate) image_probe_tx: std_mpsc::Sender<bool>,
    pub(crate) image_probe_rx: std_mpsc::Receiver<bool>,
    pub(crate) image_svc_tx: std_mpsc::Sender<Result<String, String>>,
    pub(crate) image_svc_rx: std_mpsc::Receiver<Result<String, String>>,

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
    pub(crate) codex_login: Option<tokio::sync::oneshot::Receiver<String>>,
    pub(crate) codex_login_status: String,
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
    /// Popup window state for the plugin browser.
    pub(crate) show_browser: bool,
    /// Right-click rename: the conversation being renamed and its edit buffer.
    pub(crate) renaming: Option<String>,
    pub(crate) rename_buf: String,
    /// Left conversations sidebar visibility (Ctrl+\ or rail medallion click).
    pub(crate) sidebar_open: bool,
    /// Live search query filtering conversations in the sidebar.
    pub(crate) session_query: String,
    pub(crate) right_panel: bool,
    pub(crate) right_tab: RightTab,
    /// The Members crew: parallel agent loops over one task.
    pub(crate) swarm: ui::members::Swarm,
    /// Graphical 4-lane Kanban popup window state.
    pub(crate) kanban: ui::kanban::KanbanState,
    /// Execution Targets & Permissions Studio modal state (Track 3).
    pub(crate) targets_modal: ui::targets::TargetsModalState,
    /// Async live probe results for execution targets.
    pub(crate) target_probe_rx:
        Option<std_mpsc::Receiver<harness_core::targets::TargetProbeResult>>,
    /// The task typed in the Members panel. Kept out of the composer so a
    /// crew run never competes with an open chat.
    pub(crate) crew_task: String,
    pub(crate) file_tree: ui::filetree::FileTreeState,
    pub(crate) preview: ui::preview::PreviewState,
    pub(crate) workspace_mode: ui::editor::WorkspaceMode,
    pub(crate) editor: ui::editor::EditorState,
    pub(crate) planner: ui::planner::PlannerState,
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

        let mut config = Config::load().unwrap_or_default();
        if let Ok(env_theme) = std::env::var("AURA_HARNESS_THEME") {
            if let Some(choice) = config::ThemeChoice::from_slug(&env_theme) {
                config.theme = choice;
            }
        }
        harness_core::provider::set_custom_providers(config.custom_providers.clone());
        let (model_fetch_tx, model_fetch_rx) = std_mpsc::channel();
        let (cron_tx, cron_rx) = std_mpsc::channel();
        let (channel_probe_tx, channel_probe_rx) = std_mpsc::channel();
        let (channel_send_tx, channel_send_rx) = std_mpsc::channel();
        let (image_gen_tx, image_gen_rx) = std_mpsc::channel();
        let (image_probe_tx, image_probe_rx) = std_mpsc::channel();
        let (image_svc_tx, image_svc_rx) = std_mpsc::channel();
        let auto_approve = config.auto_approve;
        let sidebar_open = config.sidebar_open;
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
        let cli_sessions = harness_core::session::list_cli_sessions(40);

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
            cli_sessions,
            source_filter: ui::sidebar::SessionSourceFilter::All,
            session: initial_session,
            bg_turns: BTreeMap::new(),
            memory_studio: ui::memory::MemoryStudioState::default(),
            skills_studio: ui::skills::SkillsStudioState::default(),
            cron_studio: ui::cron::CronStudioState::default(),
            cron_tx,
            cron_rx,
            last_cron_tick: std::time::Instant::now(),
            channels_hub: ui::channels::ChannelsHubState::default(),
            channel_probe_tx,
            channel_probe_rx,
            channel_send_tx,
            channel_send_rx,
            image_studio: ui::images::ImageStudioState::default(),
            image_gen_tx,
            image_gen_rx,
            image_probe_tx,
            image_probe_rx,
            image_svc_tx,
            image_svc_rx,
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
            view: if std::env::var("AURA_HARNESS_OPEN_SETTINGS").is_ok_and(|v| v == "1") {
                View::Settings
            } else if std::env::var("AURA_HARNESS_OPEN_CHAT").is_ok_and(|v| v == "1")
                || key_is_set(&key_input)
            {
                View::Chat
            } else {
                View::Settings
            },
            key_input,
            codex_login: None,
            codex_login_status: String::new(),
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
            show_browser: false,
            renaming: None,
            rename_buf: String::new(),
            sidebar_open: if standalone { sidebar_open } else { false },
            session_query: String::new(),
            right_panel: standalone,
            right_tab,
            swarm: ui::members::Swarm::new(),
            kanban: ui::kanban::KanbanState {
                open: std::env::var("AURA_HARNESS_OPEN_KANBAN").is_ok_and(|v| v == "1"),
                ..Default::default()
            },
            targets_modal: ui::targets::TargetsModalState::default(),
            target_probe_rx: None,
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
            planner: ui::planner::PlannerState::default(),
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
        app.sync_registry_target_and_permission();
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
        if std::env::var("AURA_HARNESS_OPEN_PLAN").is_ok_and(|v| v == "1") {
            app.view = View::Chat;
            app.workspace_mode = ui::editor::WorkspaceMode::Plan;
        }
        let wd = app.workspace_dir();
        app.memory_studio.reload();
        app.skills_studio.reload(Some(&wd));
        app.cron_studio.reload();
        app.channels_hub.reload();
        app.image_studio.reload();
        if std::env::var("AURA_HARNESS_BLANK_SLATE").is_ok_and(|v| v == "1") {
            app.new_blank_slate_session();
            app.view = View::Chat;
        }
        if let Ok(open_tgt) = std::env::var("AURA_HARNESS_OPEN_TARGETS") {
            let trimmed = open_tgt.trim();
            if !trimmed.is_empty() && trimmed != "0" {
                let select_id = if trimmed == "1" {
                    app.config.active_target.clone()
                } else {
                    trimmed.to_string()
                };
                let targets = app.config.targets.clone();
                app.targets_modal.open_for(&select_id, &targets);
            }
        }
        if let Ok(open_view) = std::env::var("AURA_HARNESS_OPEN_VIEW") {
            match open_view.trim().to_ascii_lowercase().as_str() {
                "memory" => app.view = View::Memory,
                "skills" => app.view = View::Skills,
                "cron" | "automations" => app.view = View::Cron,
                "channels" => app.view = View::Channels,
                "images" | "image" => app.view = View::Images,
                "settings" => app.view = View::Settings,
                "chat" => app.view = View::Chat,
                _ => {}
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

    /// Park an actively streaming foreground session into `bg_turns` so it keeps
    /// running in parallel while the user switches to another chat.
    fn park_active_turn(&mut self) {
        if !(self.busy || self.events.is_some()) {
            return;
        }
        let Some(sess) = self.session.take() else {
            return;
        };
        let id = sess.header.id.clone();
        self.bg_turns.insert(
            id,
            BackgroundTurn {
                session: sess,
                live: std::mem::take(&mut self.live),
                live_steps: std::mem::take(&mut self.live_steps),
                chat_subagents: std::mem::take(&mut self.chat_subagents),
                cards: std::mem::take(&mut self.cards),
                busy: self.busy,
                events: self.events.take(),
                approvals: self.approvals.take(),
                error: self.error.take(),
                unread: false,
            },
        );
        self.busy = false;
    }

    /// Promote a parked (running or recently finished) session back into the foreground.
    fn promote_turn(&mut self, id: &str) -> bool {
        let Some(turn) = self.bg_turns.remove(id) else {
            return false;
        };
        self.session = Some(turn.session);
        self.live = turn.live;
        self.live_steps = turn.live_steps;
        self.chat_subagents = turn.chat_subagents;
        self.cards = turn.cards;
        self.busy = turn.busy;
        self.events = turn.events;
        self.approvals = turn.approvals;
        self.error = turn.error;
        true
    }

    /// Start a fresh conversation without killing any in-flight turn: if the current
    /// chat is streaming, park it cleanly into `bg_turns` so both run in parallel.
    fn new_session(&mut self) {
        // Clicking + twice should not pile up identical empty chats.
        let already_blank = self.session.as_ref().is_some_and(|s| {
            s.messages.is_empty()
                && s.header.title.trim() == "New chat"
                && !s.header.blank_slate
        });
        if already_blank && !self.busy && self.events.is_none() {
            self.live.clear();
            self.live_steps.clear();
            self.chat_subagents.clear();
            self.cards.clear();
            self.error = None;
            self.focus_composer = true;
            return;
        }

        self.park_active_turn();

        let mut fresh = Session::new("New chat");
        fresh.header.profile_id = self.config.active_profile.clone();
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

    /// Start a clean-room Blank Slate session isolated from AURA.md, memory, and skills.
    pub(crate) fn new_blank_slate_session(&mut self) {
        self.park_active_turn();
        let fresh = Session::new_blank_slate("Blank slate");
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
        if self.session.as_ref().map(|s| s.header.id.as_str()) == Some(id) {
            return;
        }
        self.park_active_turn();
        if self.promote_turn(id) {
            return;
        }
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

    /// Import an `aura` CLI session JSON into native Harness storage (or reopen if already imported).
    pub(crate) fn open_cli_session(&mut self, cli_path: &std::path::Path) {
        self.park_active_turn();
        match Session::import_cli_session(cli_path) {
            Ok(imported) => {
                let id = imported.header.id.clone();
                if self.promote_turn(&id) {
                    return;
                }
                let existing_path = sessions_dir().join(format!("{id}.jsonl"));
                let session = if existing_path.is_file() {
                    Session::load(&existing_path).unwrap_or(imported)
                } else {
                    let _ = imported.save();
                    imported
                };
                self.session = Some(session);
                self.refresh_sessions();
                self.live.clear();
                self.live_steps.clear();
                self.chat_subagents.clear();
                self.cards.clear();
                self.error = None;
                self.status = Some("Imported Aura CLI session — ready to continue".into());
            }
            Err(e) => self.error = Some(format!("could not import CLI session: {e}")),
        }
    }

    fn delete_session(&mut self, id: &str) {
        if self.session.as_ref().map(|s| s.header.id.as_str()) == Some(id) {
            self.stop();
        }
        self.bg_turns.remove(id);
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
        self.cli_sessions = harness_core::session::list_cli_sessions(40);
    }

    pub(crate) fn is_blank_slate(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.header.blank_slate)
    }

    pub(crate) fn toggle_blank_slate(&mut self) {
        if let Some(sess) = self.session.as_mut() {
            sess.header.blank_slate = !sess.header.blank_slate;
            let on = sess.header.blank_slate;
            let _ = sess.save();
            self.refresh_sessions();
            self.status = Some(if on {
                "Blank Slate enabled — AURA.md, memory, and skills isolated for this chat".into()
            } else {
                "Blank Slate disabled — normal memory and skills restored".into()
            });
        } else {
            self.new_blank_slate_session();
        }
    }

    pub(crate) fn apply_profile(&mut self, profile_id: &str) {
        let Some(prof) = self
            .config
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return;
        };
        self.config.active_profile = prof.id.clone();
        if !prof.model_id.trim().is_empty() {
            self.config.model_id = prof.model_id.clone();
            self.config.base_url = harness_core::provider::base_url_for(&prof.model_id);
        }
        // Switching workspaces must not undo the user's permission choice.
        if !prof.auto_approve && self.config.effective_permission().auto_approve() {
            self.config.set_permission_preset(harness_core::targets::PermissionPreset::ConfirmMutating);
            self.sync_registry_target_and_permission();
        }
        let _ = self.config.save();
        self.status = Some(format!("Profile switched to {}", prof.name));
    }

    pub(crate) fn sync_registry_target_and_permission(&mut self) {
        let profile = self.config.active_target_profile();
        let perm = self.config.effective_permission();
        self.registry.set_target(profile.target);
        self.registry.set_permission(perm);
        if perm != harness_core::targets::PermissionPreset::ConfirmMutating {
            // The live permission change resolves any pending decision, even in parked chats.
            for card in self.cards.iter_mut().chain(
                self.bg_turns.values_mut().flat_map(|turn| turn.cards.iter_mut()),
            ) {
                card.needs_approval = false;
            }
        }
    }

    pub(crate) fn activate_target_by_query(&mut self, query: &str) -> Result<String, String> {
        let q = query.trim().to_ascii_lowercase();
        let found = self
            .config
            .targets
            .iter()
            .find(|t| {
                t.id.eq_ignore_ascii_case(&q)
                    || t.name.to_ascii_lowercase() == q
                    || (q == "local" && t.id == "local-full")
                    || (q == "sandbox" && t.id == "local-sandbox")
                    || t.name.to_ascii_lowercase().contains(&q)
            })
            .cloned();
        match found {
            Some(prof) => {
                self.config.active_target = prof.id.clone();
                self.sync_registry_target_and_permission();
                let _ = self.config.save();
                self.status = Some(format!(
                    "Target active: {} ({})",
                    prof.name,
                    prof.target.status_label()
                ));
                Ok(prof.name)
            }
            None => Err(format!("No execution target matching “{query}”")),
        }
    }

    pub(crate) fn set_permission_preset(
        &mut self,
        preset: harness_core::targets::PermissionPreset,
    ) {
        self.config.set_permission_preset(preset);
        self.sync_registry_target_and_permission();
        if let Err(e) = self.config.save() {
            self.error = Some(format!("Could not save permission preset: {e}"));
        } else {
            self.status = Some(format!("Permission preset: {}", preset.label()));
        }
    }

    pub(crate) fn handle_targets_action(&mut self, action: ui::targets::TargetsAction) {
        use ui::targets::TargetsAction;
        match action {
            TargetsAction::SetPermission(preset) => {
                self.set_permission_preset(preset);
                self.targets_modal.notice = Some(format!("Permission preset set to {}", preset.label()));
            }
            TargetsAction::Activate(id) => {
                if let Some(prof) = self.config.targets.iter().find(|t| t.id == id).cloned() {
                    self.config.active_target = prof.id.clone();
                    self.sync_registry_target_and_permission();
                    let _ = self.config.save();
                    let msg = format!(
                        "Active target: {} ({})",
                        prof.name,
                        prof.target.status_label()
                    );
                    self.targets_modal.notice = Some(msg.clone());
                    self.status = Some(msg);
                }
            }
            TargetsAction::SaveDraft(draft) => {
                if let Some(slot) = self.config.targets.iter_mut().find(|t| t.id == draft.id) {
                    *slot = draft.clone();
                } else {
                    self.config.targets.push(draft.clone());
                }
                self.sync_registry_target_and_permission();
                let _ = self.config.save();
                self.targets_modal.notice = Some(format!("Saved target “{}”", draft.name));
                self.status = Some(format!("Saved execution target “{}”", draft.name));
            }
            TargetsAction::AddTarget(profile) => {
                if !self.config.targets.iter().any(|t| t.id == profile.id) {
                    self.config.targets.push(profile.clone());
                }
                let _ = self.config.save();
                self.targets_modal.notice = Some(format!("Added target “{}”", profile.name));
            }
            TargetsAction::Delete(id) => {
                if id == "local-full" || id == "local-sandbox" {
                    return;
                }
                self.config.targets.retain(|t| t.id != id);
                if self.config.active_target == id {
                    self.config.active_target = harness_core::targets::default_target_id();
                }
                self.sync_registry_target_and_permission();
                let _ = self.config.save();
                let active_id = self.config.active_target.clone();
                let targets = self.config.targets.clone();
                self.targets_modal.select(&active_id, &targets);
                self.targets_modal.notice = Some("Deleted custom target".into());
            }
            TargetsAction::TestConnection(profile) => {
                let (tx, rx) = std_mpsc::channel();
                self.target_probe_rx = Some(rx);
                let cwd = self.workspace_dir();
                let id = profile.id.clone();
                let target = profile.target.clone();
                self.rt.spawn(async move {
                    let res = harness_core::targets::probe_target(&id, &target, &cwd).await;
                    let _ = tx.send(res);
                });
            }
        }
    }

    pub(crate) fn last_assistant_reply(&self) -> Option<String> {
        self.session.as_ref().and_then(|s| {
            s.messages
                .iter()
                .rev()
                .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
                .map(|m| m.content.trim().to_string())
        })
    }

    pub(crate) fn spawn_cron_job(&mut self, job: harness_core::cron::AutomationJob) {
        if self.cron_studio.running_ids.contains(&job.id) {
            return;
        }
        self.cron_studio.running_ids.insert(job.id.clone());
        let http = self.http.clone();
        let target = self.config.active_target_profile().target;
        let cwd = self.workspace_dir();
        let model_id = if self.config.model_id.trim().is_empty() {
            "deepseek-flash".to_string()
        } else {
            self.config.model_id.clone()
        };
        let fallback_key = self.api_key.clone();
        let tx = self.cron_tx.clone();
        self.rt.spawn(async move {
            let outcome = harness_core::cron::execute_job(
                http,
                job,
                target,
                cwd,
                model_id,
                fallback_key,
            )
            .await;
            let _ = tx.send(outcome);
        });
    }

    pub(crate) fn tick_cron_scheduler(&mut self) {
        if self.last_cron_tick.elapsed() < Duration::from_secs(5) {
            return;
        }
        self.last_cron_tick = std::time::Instant::now();
        let now = chrono::Local::now();
        let due_jobs: Vec<harness_core::cron::AutomationJob> =
            harness_core::cron::has_any_due(&self.cron_studio.jobs, now)
                .into_iter()
                .filter(|j| !self.cron_studio.running_ids.contains(&j.id))
                .cloned()
                .collect();
        for job in due_jobs {
            self.spawn_cron_job(job);
        }
    }

    pub(crate) fn handle_cron_action(&mut self, action: ui::cron::CronAction) {
        use ui::cron::CronAction;
        match action {
            CronAction::Reload => {
                self.cron_studio.reload();
                self.cron_studio.notice = Some("Reloaded automations.json".into());
            }
            CronAction::SaveJob(job) => {
                if let Err(e) = job.schedule.validate() {
                    self.cron_studio.notice = Some(format!("Invalid schedule: {e}"));
                    return;
                }
                if let Some(slot) = self.cron_studio.jobs.iter_mut().find(|j| j.id == job.id) {
                    *slot = job.clone();
                } else {
                    self.cron_studio.jobs.push(job.clone());
                }
                match harness_core::cron::save_jobs(&self.cron_studio.jobs) {
                    Ok(()) => {
                        self.cron_studio.notice = Some(format!("Saved automation “{}”", job.name));
                        self.status = Some(format!("Saved automation “{}”", job.name));
                    }
                    Err(e) => self.cron_studio.notice = Some(format!("Save failed: {e}")),
                }
            }
            CronAction::DeleteJob(id) => {
                self.cron_studio.jobs.retain(|j| j.id != id);
                let _ = harness_core::cron::save_jobs(&self.cron_studio.jobs);
                self.cron_studio.selected_id = None;
                self.cron_studio.draft = None;
                self.cron_studio.dirty = false;
                self.cron_studio.reload();
                self.cron_studio.notice = Some("Deleted automation".into());
            }
            CronAction::ToggleEnabled(id) => {
                if let Some(job) = self.cron_studio.jobs.iter_mut().find(|j| j.id == id) {
                    job.enabled = !job.enabled;
                    let enabled_now = job.enabled;
                    let name = job.name.clone();
                    let _ = harness_core::cron::save_jobs(&self.cron_studio.jobs);
                    self.cron_studio.notice = Some(format!(
                        "{} “{}”",
                        if enabled_now { "Enabled" } else { "Paused" },
                        name
                    ));
                }
            }
            CronAction::RunNow(job) => {
                if let Some(slot) = self.cron_studio.jobs.iter_mut().find(|j| j.id == job.id) {
                    *slot = job.clone();
                } else {
                    self.cron_studio.jobs.push(job.clone());
                }
                let _ = harness_core::cron::save_jobs(&self.cron_studio.jobs);
                self.cron_studio.notice = Some(format!("Running “{}”…", job.name));
                self.spawn_cron_job(job);
            }
        }
    }

    pub(crate) fn handle_channels_action(&mut self, action: ui::channels::ChannelsAction) {
        use ui::channels::ChannelsAction;
        match action {
            ChannelsAction::Reload => {
                self.channels_hub.reload();
            }
            ChannelsAction::ProbeOne(id) => {
                self.channels_hub.probing.insert(id.clone());
                let tx = self.channel_probe_tx.clone();
                self.rt.spawn(async move {
                    let res = harness_core::channels::probe_channel(&id).await;
                    let _ = tx.send(res);
                });
            }
            ChannelsAction::ProbeAll => {
                let ids: Vec<String> = self
                    .channels_hub
                    .channels
                    .iter()
                    .filter(|c| c.configured)
                    .map(|c| c.id.clone())
                    .collect();
                for id in ids {
                    self.channels_hub.probing.insert(id.clone());
                    let tx = self.channel_probe_tx.clone();
                    self.rt.spawn(async move {
                        let res = harness_core::channels::probe_channel(&id).await;
                        let _ = tx.send(res);
                    });
                }
            }
            ChannelsAction::Send {
                channel_id,
                target,
                subject,
                body,
            } => {
                self.channels_hub.sending = true;
                self.channels_hub.last_send = None;
                let tx = self.channel_send_tx.clone();
                let cid = channel_id.clone();
                self.rt.spawn(async move {
                    let res = harness_core::channels::send_channel_message(
                        &cid, &target, &subject, &body,
                    )
                    .await;
                    let msg = match res {
                        Ok(summary) => harness_core::channels::ChannelSendResult {
                            channel_id: cid,
                            ok: true,
                            summary,
                        },
                        Err(e) => harness_core::channels::ChannelSendResult {
                            channel_id: cid,
                            ok: false,
                            summary: e.to_string(),
                        },
                    };
                    let _ = tx.send(msg);
                });
            }
            ChannelsAction::LoadLastReply => {
                if let Some(reply) = self.last_assistant_reply() {
                    self.channels_hub.compose_body = reply;
                }
            }
            ChannelsAction::AddWebhook(hook) => {
                let mut hooks = harness_core::channels::load_webhooks();
                hooks.retain(|h| h.id != hook.id);
                let new_id = format!("webhook:{}", hook.id);
                hooks.push(hook);
                let _ = harness_core::channels::save_webhooks(&hooks);
                self.channels_hub.reload();
                self.channels_hub.select(&new_id);
            }
            ChannelsAction::DeleteWebhook(hook_id) => {
                let mut hooks = harness_core::channels::load_webhooks();
                hooks.retain(|h| h.id != hook_id);
                let _ = harness_core::channels::save_webhooks(&hooks);
                self.channels_hub.selected_id = None;
                self.channels_hub.reload();
            }
        }
    }

    pub(crate) fn probe_local_sdxs_async(&self) {
        let http = self.http.clone();
        let tx = self.image_probe_tx.clone();
        self.rt.spawn(async move {
            let online = harness_core::images::probe_local_sdxs(&http).await;
            let _ = tx.send(online);
        });
    }

    pub(crate) fn handle_image_studio_action(&mut self, action: ui::images::ImageStudioAction) {
        use ui::images::ImageStudioAction;
        match action {
            ImageStudioAction::Reload => {
                self.image_studio.reload();
                self.probe_local_sdxs_async();
            }
            ImageStudioAction::ProbeLocalSdxs => {
                self.probe_local_sdxs_async();
            }
            ImageStudioAction::ControlLocalSdxs(start) => {
                self.image_studio.service_busy = true;
                self.image_studio.error = None;
                let tx = self.image_svc_tx.clone();
                let probe_tx = self.image_probe_tx.clone();
                let http = self.http.clone();
                self.rt.spawn(async move {
                    let res = harness_core::images::control_local_sdxs_service(start)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(res);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let online = harness_core::images::probe_local_sdxs(&http).await;
                    let _ = probe_tx.send(online);
                });
            }
            ImageStudioAction::PickSourceFile => {
                let picked = self.rt.block_on(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file(),
                );
                if let Some(handle) = picked {
                    self.image_studio.source_path = handle.path().display().to_string();
                }
            }
            ImageStudioAction::Generate(req) => {
                self.image_studio.generating = true;
                self.image_studio.error = None;
                self.image_studio.notice = None;
                let http = self.http.clone();
                let tx = self.image_gen_tx.clone();
                self.rt.spawn(async move {
                    let res = harness_core::images::generate_or_edit(&http, &req)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(res);
                });
            }
            ImageStudioAction::AttachToChat(path) => match attach::read_attachment(&path) {
                Ok(att) => {
                    self.attachments.push(att);
                    self.view = View::Chat;
                    self.workspace_mode = ui::editor::WorkspaceMode::Chat;
                    self.focus_composer = true;
                    self.status = Some(format!("Attached {} to chat", path.display()));
                }
                Err(e) => {
                    self.image_studio.error = Some(format!("Could not attach image: {e}"));
                }
            },
            ImageStudioAction::SetAsWallpaper(path) => {
                self.config.background_image = path.display().to_string();
                let _ = self.config.save();
                self.image_studio.notice = Some("Applied as workspace wallpaper".into());
                self.status = Some("Workspace wallpaper updated".into());
            }
            ImageStudioAction::Delete(path) => {
                if let Err(e) = harness_core::images::delete_generated_image(&path) {
                    self.image_studio.error = Some(format!("Delete failed: {e}"));
                } else {
                    self.image_studio.textures.remove(&path);
                    self.image_studio.selected_path = None;
                    self.image_studio.reload();
                    self.image_studio.notice = Some("Deleted image".into());
                }
            }
        }
    }

    pub(crate) fn running_session_ids(&self) -> std::collections::BTreeSet<String> {
        let mut set = std::collections::BTreeSet::new();
        if self.busy {
            if let Some(s) = &self.session {
                set.insert(s.header.id.clone());
            }
        }
        for (id, turn) in &self.bg_turns {
            if turn.busy || turn.events.is_some() {
                set.insert(id.clone());
            }
        }
        set
    }

    pub(crate) fn approval_session_ids(&self) -> std::collections::BTreeSet<String> {
        let mut set = std::collections::BTreeSet::new();
        if self.cards.iter().any(|c| c.awaiting_approval()) {
            if let Some(s) = &self.session {
                set.insert(s.header.id.clone());
            }
        }
        for (id, turn) in &self.bg_turns {
            if turn.cards.iter().any(|c| c.awaiting_approval()) {
                set.insert(id.clone());
            }
        }
        set
    }

    pub(crate) fn unread_session_ids(&self) -> std::collections::BTreeSet<String> {
        self.bg_turns
            .iter()
            .filter(|(_, t)| t.unread && !t.busy)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub(crate) fn bg_running_count(&self) -> usize {
        self.bg_turns
            .values()
            .filter(|t| t.busy || t.events.is_some())
            .count()
    }

    pub(crate) fn parallel_running_count(&self) -> usize {
        self.bg_running_count() + usize::from(self.busy)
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

    fn check_mcp(&mut self) {
        if self.mcp_rx.is_some() {
            return;
        }
        let servers: BTreeMap<_, _> = self.plugins.mcp.iter()
            .filter(|(name, server)| server.enabled && !self.mcp_tool_counts.contains_key(*name))
            .map(|(name, server)| (name.clone(), server.clone()))
            .collect();
        if servers.is_empty() {
            self.status = Some("All enabled MCP servers are already connected.".into());
            return;
        }
        for name in servers.keys() {
            self.mcp_errors.remove(name);
            self.mcp_connecting.insert(name.clone());
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.mcp_rx = Some(rx);
        self.rebuild_mcp_status();
        self.rt.spawn(mcp::connect_streaming(servers, tx));
    }

    fn reconnect(&mut self) {
        self.registry.reload_plugins(&self.plugins);
        self.sync_registry_target_and_permission();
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
                if let std::collections::btree_map::Entry::Vacant(entry) = self.plugins.mcp.entry(name) {
                    entry.insert(srv);
                    count += 1;
                }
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
                server,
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
            ui::model_factory::ModelFactoryAction::OpenCodexSettings => {
                self.model_factory.open = false;
                self.view = View::Settings;
                ui::settings::open_model_tab(ctx);
            }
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
            let is_codex = harness_core::provider::detect_provider_kind(&self.config.model_id)
                == harness_core::provider::TransportClass::Codex;
            self.error = Some(if is_codex {
                "Sign in under Settings → Model & Providers → ChatGPT accounts.".into()
            } else {
                "Add an API key for your selected model in Settings.".into()
            });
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
        let blank_slate = session.header.blank_slate;
        let mut history = Vec::new();
        let active_profile = self
            .config
            .profiles
            .iter()
            .find(|p| p.id == self.config.active_profile);
        let profile_prompt = active_profile
            .map(|p| p.system_prompt.as_str())
            .unwrap_or("");
        let use_memory = active_profile.map(|p| p.use_memory).unwrap_or(true);
        let use_skills = active_profile.map(|p| p.use_skills).unwrap_or(true);
        let combined_prompt = effective_system_prompt(
            &self.config.agent_preset,
            &self.config.system_prompt,
        );
        let skills_prompt = if use_skills && !blank_slate {
            harness_core::skills::render_skills_prompt(
                &self.skills_studio.skills,
                &self.config.pinned_skills,
                &self.config.disabled_skills,
                &work_prompt,
            )
        } else {
            String::new()
        };
        let aura_md = if use_memory && !blank_slate {
            self.memory_studio.aura_md.as_str()
        } else {
            ""
        };
        let mut system = system_message_with_context(
            &combined_prompt,
            profile_prompt,
            aura_md,
            &skills_prompt,
            &project_dir,
            blank_slate,
        );
        if self.config.effective_permission().auto_approve() {
            system.push_str("\n\nFull Access is active. For the requested work, use shell and file tools directly without asking for routine tool approval in chat.");
        }
        if let Some(target_notice) = self.config.active_target_profile().target.prompt_notice() {
            if !system.is_empty() {
                system.push_str("\n\n");
            }
            system.push_str(&target_notice);
        }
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

        self.ensure_mcp_for_work(&task, project_dir_is_usable(&project_dir).then_some(project_dir.as_path()));
        let mut registry = self.registry.clone();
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

        // Drain every concurrently executing background chat session.
        let mut any_bg_active = false;
        let mut any_key_rotated = false;
        for turn in self.bg_turns.values_mut() {
            let mut bg_batch = Vec::new();
            let mut bg_disconnected = false;
            if let Some(rx) = turn.events.as_mut() {
                any_bg_active = true;
                loop {
                    match rx.try_recv() {
                        Ok(ev) => bg_batch.push(ev),
                        Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                        Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                            bg_disconnected = true;
                            break;
                        }
                    }
                }
            }
            for ev in bg_batch {
                match ev {
                    LoopEvent::Reasoning(text) => {
                        turn.live.touch_reasoning();
                        turn.live.reasoning.push_str(&text);
                    }
                    LoopEvent::Content(text) => turn.live.content.push_str(&text),
                    LoopEvent::ToolRequested {
                        call_id,
                        name,
                        summary,
                        needs_approval,
                    } => {
                        let needs_approval = needs_approval
                            && self.registry.permission() == harness_core::targets::PermissionPreset::ConfirmMutating;
                        turn.cards
                            .push(ToolCard::new(call_id, name, summary, needs_approval));
                    }
                    LoopEvent::ToolFinished {
                        call_id,
                        name,
                        output,
                        is_error,
                    } => {
                        let shown = agent::truncate_for_display(&output, 4000);
                        if let Some(card) = turn.cards.iter_mut().find(|c| c.call_id == call_id) {
                            card.output = Some(shown);
                            card.is_error = is_error;
                        } else {
                            let mut card =
                                ToolCard::new(call_id.clone(), name, String::new(), false);
                            card.output = Some(shown);
                            card.is_error = is_error;
                            turn.cards.push(card);
                        }
                        turn.session.messages.push(Message::tool_result(call_id, output));
                        let _ = turn.session.save();
                    }
                    LoopEvent::TurnComplete(message) => {
                        turn.session.messages.push(message);
                        turn.live.clear();
                        if turn.busy {
                            turn.live.touch_thinking();
                        }
                        let _ = turn.session.save();
                    }
                    LoopEvent::StepsUpdated(steps) => turn.live_steps = steps,
                    LoopEvent::Subagent(progress) => {
                        if let Some(existing) = turn
                            .chat_subagents
                            .iter_mut()
                            .find(|s| s.call_id == progress.call_id)
                        {
                            *existing = progress;
                        } else {
                            turn.chat_subagents.push(progress);
                        }
                    }
                    LoopEvent::KeyRotated(notice) => {
                        self.status = Some(notice);
                        any_key_rotated = true;
                    }
                    LoopEvent::Finished { .. } => {
                        turn.busy = false;
                        turn.unread = true;
                        turn.live.freeze_reasoning_clock();
                    }
                    LoopEvent::Failed(message) => {
                        turn.error = Some(message);
                        turn.busy = false;
                        turn.unread = true;
                    }
                }
            }
            if bg_disconnected {
                turn.events = None;
                turn.approvals = None;
                turn.busy = false;
                turn.unread = true;
                turn.live.freeze_reasoning_clock();
                let _ = turn.session.save();
            }
        }
        if any_key_rotated {
            self.model_factory
                .refresh_all_pool_summaries(&self.config.custom_providers);
        }
        if any_bg_active {
            ctx.request_repaint();
        }

        // Drain async execution target health probes.
        if let Some(rx) = self.target_probe_rx.as_ref() {
            let mut got = None;
            if let Ok(res) = rx.try_recv() {
                got = Some(res);
            }
            if let Some(res) = got {
                self.targets_modal.probing = None;
                self.targets_modal
                    .probe_results
                    .insert(res.target_id.clone(), res);
                self.target_probe_rx = None;
                ctx.request_repaint();
            } else if self.targets_modal.probing.is_some() {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        // Background Cron scheduler tick + async run results.
        self.tick_cron_scheduler();
        let mut cron_changed = false;
        while let Ok(outcome) = self.cron_rx.try_recv() {
            self.cron_studio.running_ids.remove(&outcome.job_id);
            if let Some(job) = self
                .cron_studio
                .jobs
                .iter_mut()
                .find(|j| j.id == outcome.job_id)
            {
                let job_name = job.name.clone();
                let ok = outcome.log.ok;
                let ms = outcome.log.duration_ms;
                job.record_run(outcome.log);
                if self.cron_studio.selected_id.as_deref() == Some(job.id.as_str())
                    && !self.cron_studio.dirty
                {
                    self.cron_studio.draft = Some(job.clone());
                }
                let msg = format!(
                    "Automation “{job_name}” {} ({ms} ms)",
                    if ok { "succeeded" } else { "failed" }
                );
                self.cron_studio.notice = Some(msg.clone());
                self.status = Some(msg);
                cron_changed = true;
            }
        }
        if cron_changed {
            let _ = harness_core::cron::save_jobs(&self.cron_studio.jobs);
            ctx.request_repaint();
        }
        if !self.cron_studio.running_ids.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Drain Unified Channels Hub async probes & sends.
        while let Ok(res) = self.channel_probe_rx.try_recv() {
            self.channels_hub.probing.remove(&res.channel_id);
            self.channels_hub
                .probe_results
                .insert(res.channel_id.clone(), res);
            ctx.request_repaint();
        }
        while let Ok(sent) = self.channel_send_rx.try_recv() {
            self.channels_hub.sending = false;
            if sent.ok {
                self.status = Some(sent.summary.clone());
            }
            self.channels_hub.last_send = Some(sent);
            ctx.request_repaint();
        }
        if !self.channels_hub.probing.is_empty() || self.channels_hub.sending {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Drain Image Studio async generation, SDXS probe, and systemd control events.
        while let Ok(online) = self.image_probe_rx.try_recv() {
            self.image_studio.local_sdxs_online = Some(online);
            ctx.request_repaint();
        }
        while let Ok(res) = self.image_svc_rx.try_recv() {
            self.image_studio.service_busy = false;
            match res {
                Ok(msg) => {
                    self.image_studio.notice = Some(msg.clone());
                    self.status = Some(msg);
                }
                Err(e) => self.image_studio.error = Some(e),
            }
            ctx.request_repaint();
        }
        while let Ok(res) = self.image_gen_rx.try_recv() {
            self.image_studio.generating = false;
            match res {
                Ok(rec) => {
                    let msg = format!("Saved {} ({:.1}s)", rec.id, rec.duration_ms as f32 / 1000.0);
                    self.image_studio.selected_path = Some(rec.path.clone());
                    self.image_studio.reload();
                    self.image_studio.notice = Some(msg.clone());
                    self.status = Some(msg);
                }
                Err(e) => self.image_studio.error = Some(e),
            }
            ctx.request_repaint();
        }
        if self.image_studio.generating || self.image_studio.service_busy {
            ctx.request_repaint_after(Duration::from_millis(100));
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
                let needs_approval = needs_approval
                    && self.registry.permission() == harness_core::targets::PermissionPreset::ConfirmMutating;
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
        let Some(card) = self.cards.iter_mut().find(|c| c.call_id == call_id && c.awaiting_approval()) else {
            return;
        };
        if let Some(tx) = self.approvals.as_mut() {
            if tx.try_send(decision.clone()).is_ok() {
                card.decision = Some(decision);
            }
        }
    }

    // ---- settings actions -------------------------------------------------

    fn apply_settings(&mut self, action: SettingsAction, ctx: &egui::Context) {
        match action {
            SettingsAction::LoginCodex(label) if self.codex_login.is_none() => {
                self.codex_login_status = "Waiting for ChatGPT sign-in in your browser…".into();
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.codex_login = Some(rx);
                let ctx = ctx.clone();
                self.rt.spawn(async move {
                    let result = harness_core::provider::codex::aura_command("aura")
                        .args(["login", "chatgpt", "--account", &label])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .kill_on_drop(true)
                        .output()
                        .await;
                    let message = match result {
                        Ok(output) if output.status.success() => "ChatGPT account saved.",
                        Ok(_) => "Sign-in failed. Run aura login chatgpt --account <label> for details.",
                        Err(_) => "Could not start Aura Code. Install or update it to add ChatGPT accounts.",
                    };
                    let _ = tx.send(message.to_owned());
                    ctx.request_repaint();
                });
            }
            SettingsAction::LoginCodex(_) => {}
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
            SettingsAction::SetPermission(preset) => self.set_permission_preset(preset),
            SettingsAction::SaveConfig => {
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
            SettingsAction::CheckMcp => self.check_mcp(),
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
            SidebarAction::NewBlankSlate => {
                self.new_blank_slate_session();
                self.view = View::Chat;
                self.focus_composer = true;
            }
            SidebarAction::Open(id) => {
                self.open_session(&id);
                self.view = View::Chat;
                self.focus_composer = true;
            }
            SidebarAction::OpenCli(path) => {
                self.open_cli_session(&path);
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
            SidebarAction::Collapse => {
                self.sidebar_open = false;
                self.config.sidebar_open = false;
                let _ = self.config.save();
            }
        }
    }

    pub(crate) fn handle_memory_action(&mut self, action: ui::memory::MemoryAction) {
        match action {
            ui::memory::MemoryAction::Refresh => {
                self.memory_studio.reload();
                self.memory_studio.banner = Some(("Reloaded shared memory & AURA.md".into(), false));
            }
            ui::memory::MemoryAction::SaveAuraMd(content) => {
                match harness_core::memory::save_aura_md(&content) {
                    Ok(()) => {
                        self.memory_studio.aura_md = content;
                        self.memory_studio.aura_md_dirty = false;
                        self.memory_studio.banner = Some(("Saved ~/AURA.md".into(), false));
                    }
                    Err(e) => {
                        self.memory_studio.banner = Some((e.to_string(), true));
                    }
                }
            }
            ui::memory::MemoryAction::SaveNote(note) => {
                let dir = self.memory_studio.store_dir.clone();
                match harness_core::memory::save_note(&dir, &note) {
                    Ok(saved) => {
                        self.memory_studio.reload();
                        self.memory_studio.select_note(&saved);
                        self.memory_studio.banner = Some((
                            format!("Saved {} and synced MEMORY.md", saved.filename),
                            false,
                        ));
                    }
                    Err(e) => {
                        self.memory_studio.banner = Some((e.to_string(), true));
                    }
                }
            }
            ui::memory::MemoryAction::DeleteNote(filename) => {
                let dir = self.memory_studio.store_dir.clone();
                match harness_core::memory::delete_note(&dir, &filename) {
                    Ok(()) => {
                        self.memory_studio.reload();
                        self.memory_studio.banner = Some((format!("Deleted {filename}"), false));
                    }
                    Err(e) => {
                        self.memory_studio.banner = Some((e.to_string(), true));
                    }
                }
            }
            ui::memory::MemoryAction::InsertInChat(snippet) => {
                if !self.draft.trim().is_empty() {
                    self.draft.push_str("\n\n");
                }
                self.draft.push_str(&snippet);
                self.view = View::Chat;
                self.focus_composer = true;
            }
        }
    }

    pub(crate) fn handle_skills_action(&mut self, action: ui::skills::SkillsAction) {
        let wd = self.workspace_dir();
        match action {
            ui::skills::SkillsAction::Refresh => {
                self.skills_studio.reload(Some(&wd));
                self.skills_studio.banner = Some((
                    format!("Scanned {} local skills", self.skills_studio.skills.len()),
                    false,
                ));
            }
            ui::skills::SkillsAction::SetMode(id, mode) => {
                self.config.pinned_skills.retain(|saved| saved != &id);
                self.config.disabled_skills.retain(|saved| saved != &id);
                match mode {
                    ui::skills::SkillMode::Auto => {}
                    ui::skills::SkillMode::Pin => self.config.pinned_skills.push(id),
                    ui::skills::SkillMode::Off => self.config.disabled_skills.push(id),
                }
                if let Err(error) = self.config.save() {
                    self.skills_studio.banner = Some((error.to_string(), true));
                }
            }
            ui::skills::SkillsAction::SaveSkill {
                name,
                description,
                body,
            } => {
                let root = harness_core::skills::primary_skills_dir();
                match harness_core::skills::save_skill(&root, &name, &description, &body) {
                    Ok(saved) => {
                        self.skills_studio.reload(Some(&wd));
                        self.skills_studio.select_skill(&saved);
                        self.skills_studio.banner = Some((
                            format!("Saved reusable skill to {}", saved.path.display()),
                            false,
                        ));
                    }
                    Err(e) => {
                        self.skills_studio.banner = Some((e.to_string(), true));
                    }
                }
            }
            ui::skills::SkillsAction::PackageCurrentChat => {
                if let Some(sess) = &self.session {
                    let (name, desc, body) = harness_core::skills::draft_skill_from_session(sess);
                    self.skills_studio.start_new_skill(name, desc, body);
                    self.skills_studio.banner = Some((
                        "Drafted SKILL.md from current chat — review and click Save SKILL.md".into(),
                        false,
                    ));
                } else {
                    self.skills_studio.banner =
                        Some(("Open a chat conversation first to package it as a skill".into(), true));
                }
            }
            ui::skills::SkillsAction::UseInChat(snippet) => {
                if !self.draft.trim().is_empty() {
                    self.draft.push_str("\n\n");
                }
                self.draft.push_str(&snippet);
                self.view = View::Chat;
                self.focus_composer = true;
            }
        }
    }

    pub(crate) fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
        self.config.sidebar_open = self.sidebar_open;
        let _ = self.config.save();
    }

    pub(crate) fn select_theme(&mut self, choice: harness_core::config::ThemeChoice) {
        self.config.theme = choice;
        if let Err(e) = self.config.save() {
            self.error = Some(format!("could not save settings: {e}"));
        }
    }

    pub(crate) fn toggle_chrome_bridge(&mut self) {
        if self
            .plugins
            .mcp
            .get("aura_chrome")
            .is_some_and(|c| c.enabled && !self.mcp_errors.contains_key("aura_chrome"))
        {
            self.right_panel = true;
            self.right_tab = RightTab::Plugins;
        } else {
            if let Some(cfg) = self.plugins.mcp.get_mut("aura_chrome") {
                cfg.enabled = true;
            } else {
                self.plugins = harness_core::config::with_chrome_plugin(
                    std::mem::take(&mut self.plugins),
                );
            }
            let _ = self.plugins.save();
            self.reconnect();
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
New projects belong in /mnt/onedata/projects/<project-name>. Treat this as the default workspace even when this app or agent starts from the system drive. Before creating a project, check that folder for an existing project and continue it when appropriate.\n\n\
Execute tasks thoroughly using the autonomous engineering loop:
1. For non-trivial multi-step work, maintain a live plan with `update_steps`.
2. Batch independent `read_file`, `grep`, `glob`, and `list_files` calls in parallel, and delegate deep multi-file investigation or isolated checks to `spawn_subagent`.
3. Verify every edit with tests, builds, or direct file inspection before reporting completion. Only state paths, symbols, and outputs actually observed.
4. Strict transcript truthfulness: never invent, embellish, or fabricate user messages, questions asked, approvals, or decisions in reports or summaries. Only attribute to the user or yourself exchanges that literally appear in the current conversation history; if earlier context is missing or compacted, say so instead of reconstructing a plausible narrative.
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

/// Build the complete turn system message. In **Blank Slate** mode, strips
/// `AURA.md`, custom profile overlays, and reusable skills completely so the
/// chat executes in a clean room with zero cross-session bleed.
pub(crate) fn system_message_with_context(
    prompt: &str,
    profile_prompt: &str,
    aura_md: &str,
    skills_prompt: &str,
    root: &std::path::Path,
    blank_slate: bool,
) -> String {
    if blank_slate {
        return system_message("", root);
    }
    let mut parts: Vec<String> = Vec::new();
    let base = system_message(prompt, root);
    if !base.trim().is_empty() {
        parts.push(base);
    }
    if !profile_prompt.trim().is_empty() {
        parts.push(format!("## Active Profile Instructions\n{}", profile_prompt.trim()));
    }
    if !aura_md.trim().is_empty() {
        let trimmed: String = aura_md.trim().chars().take(6000).collect();
        parts.push(format!("## Standing Rules (AURA.md)\n{trimmed}"));
    }
    if !skills_prompt.trim().is_empty() {
        parts.push(skills_prompt.trim().to_string());
    }
    parts.join("\n\n")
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
        #[cfg(target_os = "linux")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        })),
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
    fn blank_slate_strips_memory_profile_and_skills_from_system_prompt() {
        let normal = system_message_with_context(
            "custom prompt",
            "strict coding profile",
            "# Standing rules\nAlways remember Dusan",
            "## Pinned Active Skills\n### Skill: release-check",
            std::path::Path::new("/tmp"),
            false,
        );
        assert!(normal.contains("strict coding profile"));
        assert!(normal.contains("Always remember Dusan"));
        assert!(normal.contains("release-check"));

        let isolated = system_message_with_context(
            "custom prompt",
            "strict coding profile",
            "# Standing rules\nAlways remember Dusan",
            "## Pinned Active Skills\n### Skill: release-check",
            std::path::Path::new("/tmp"),
            true,
        );
        assert!(!isolated.contains("custom prompt"));
        assert!(!isolated.contains("strict coding profile"));
        assert!(!isolated.contains("Always remember Dusan"));
        assert!(!isolated.contains("release-check"));
        assert!(isolated.contains("/tmp"));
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
