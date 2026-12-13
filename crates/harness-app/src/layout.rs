//! Top-level egui layout — the `eframe::App::update` render pass,
//! moved out of `main.rs` to keep both under the size ceiling.

use std::time::Duration;

use eframe::egui;

use harness_core::agent::Approval;
use harness_core::api::Message;

use crate::theme;
use crate::ui;
use crate::ui::chat::{ChatAction, ChatState, QuickAction};
use crate::ui::editor::{EditorAction, WorkspaceMode};
use crate::ui::filetree::FileTreeAction;
use crate::ui::input::{ComposerAction, ComposerState};
use crate::ui::planner::PlannerAction;
use crate::ui::plugin_browser::BrowserState;
use crate::ui::rail::{RailAction, RailDestination, RailState};
use crate::ui::settings::SettingsState;
use crate::ui::sidebar::SidebarState;
use crate::ui::statusbar::{ChromeChipState, StatusBarAction, StatusBarState};
use crate::ui::terminal::TerminalAction;
use crate::ui::topbar::{TopBarAction, TopBarState};
use crate::ui::RightTab;
use crate::{load_img_texture, App, View};

// egui stores the panel frame's width after rendering. Let the resize handle
// own that width even when a nested widget requests more horizontal space.
fn panel_contents<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    let result = contents(&mut child);
    ui.allocate_rect(rect, egui::Sense::hover());
    result
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_app(ctx, None);
        // Mirror any egui label/selection copy (Ctrl+C) cleanly to native Wayland/X11 clipboard
        ui::mirror_egui_copied_text(ctx);
    }
}

impl App {
    pub(crate) fn render_app(&mut self, ctx: &egui::Context, mut host_ui: Option<&mut egui::Ui>) {
        macro_rules! show_panel {
            ($panel:expr, |$ui:ident| $body:expr) => {
                if let Some(ref mut parent) = host_ui {
                    $panel.show_inside(parent, |$ui| $body);
                } else {
                    $panel.show(ctx, |$ui| $body);
                }
            };
        }
        if let Some(login) = &mut self.codex_login {
            match login.try_recv() {
                Ok(status) => {
                    self.codex_login_status = status;
                    self.codex_login = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.codex_login_status = "ChatGPT sign-in was interrupted.".into();
                    self.codex_login = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            }
        }
        self.drain_events(ctx);
        self.drain_swarm(ctx);
        self.absorb_mcp();
        self.pump_online_search();
        self.pump_directory();
        self.pump_analyze(ctx);
        self.pump_model_fetch(ctx);
        self.pump_voice(ctx);
        self.pump_engine(ctx);
        // Drag-and-drop anywhere on the window attaches to the composer.
        self.absorb_dropped_files(ctx);
        // Drop-zone cue while files are dragged over the window.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ctx.screen_rect().shrink(6.0);
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop-zone"),
            ));
            p.rect_stroke(r, 10.0, egui::Stroke::new(2.0_f32, theme::accent()));
            let msg = if self.terminal.open {
                "Drop to paste path(s) into the terminal"
            } else {
                "Drop to attach"
            };
            p.text(
                r.center_top() + egui::vec2(0.0, 28.0),
                egui::Align2::CENTER_CENTER,
                msg,
                egui::FontId::proportional(14.0),
                theme::accent(),
            );
            ctx.request_repaint();
        }

        let term_focused = self.terminal.open && self.terminal.terminal_focused;

        // Ctrl+J or Ctrl+` toggles the interactive PTY terminal drawer.
        if ctx.input(|i| {
            i.modifiers.command
                && (i.key_pressed(egui::Key::J) || i.key_pressed(egui::Key::Backtick))
        }) {
            let cwd = self.workspace_dir();
            self.terminal.toggle_drawer(&cwd);
            if self.terminal.open {
                self.view = View::Chat;
            }
        }
        // Ctrl+, toggles Settings.
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Comma)) {
            self.view = match self.view {
                View::Settings => View::Chat,
                _ => View::Settings,
            };
        }
        if !term_focused {
            // Ctrl+E cycles Chat -> Split -> Code -> Chat.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::E)) {
                self.view = View::Chat;
                self.workspace_mode = match self.workspace_mode {
                    WorkspaceMode::Chat => WorkspaceMode::Split,
                    WorkspaceMode::Split => WorkspaceMode::Code,
                    WorkspaceMode::Code => WorkspaceMode::Plan,
                    WorkspaceMode::Plan => WorkspaceMode::Chat,
                };
                if self.workspace_mode.has_editor() {
                    self.editor.focus_active();
                }
            }
            // Ctrl+L jumps straight to Plan Studio (or back to Chat).
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::L)) {
                self.view = View::Chat;
                self.workspace_mode = if self.workspace_mode == WorkspaceMode::Plan {
                    WorkspaceMode::Chat
                } else {
                    WorkspaceMode::Plan
                };
            }
            // Ctrl+\ toggles the left conversations sidebar.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Backslash)) {
                self.toggle_sidebar();
            }
            // Ctrl+B toggles the right panel, so closing it is never a one-way
            // trip (the panel's own ✕ has no way back on its own).
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
                self.right_panel = !self.right_panel;
            }
            // Ctrl+K toggles the graphical Subagent Kanban Board popup window.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
                self.kanban.open = !self.kanban.open;
            }
            // Ctrl+Shift+T toggles the Execution Targets & Permissions Switcher.
            if ctx.input(|i| {
                i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::T)
            }) {
                if self.targets_modal.open {
                    self.targets_modal.open = false;
                } else {
                    let active_id = self.config.active_target.clone();
                    let targets = self.config.targets.clone();
                    self.targets_modal.open_for(&active_id, &targets);
                }
            }
            // Ctrl+Shift+N starts a Blank Slate clean-room chat; Ctrl+N starts a normal chat.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::N)) {
                if ctx.input(|i| i.modifiers.shift) {
                    self.new_blank_slate_session();
                } else {
                    self.new_session();
                }
                self.view = View::Chat;
                self.focus_composer = true;
            }
            // Ctrl+P opens the command palette, the same shortcut as the TUI.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::P)) {
                self.palette.open = !self.palette.open;
                self.palette.selected = 0;
            }
        }
        // Typing a bare "/" or ":" opens the palette; drifting into a path
        // ("/home/…") closes it again, so pasted paths stay prompts.
        {
            let typed = self.draft.trim_start();
            let first = typed.split_whitespace().next().unwrap_or("");
            if typed == "/" || typed == ":" {
                self.palette.open = true;
                self.palette.selected = 0;
            }
            if self.palette.open {
                let is_command_shaped = (typed.starts_with('/') || typed.starts_with(':'))
                    && !first.trim_start_matches(&['/', ':'][..]).contains('/');
                if typed.is_empty() || !is_command_shaped {
                    self.palette.open = false;
                }
            }
        }

        // Repaint immediately when the theme picker moves, so it can be tried
        // before it is saved.
        if self.config.theme != self.applied_theme {
            self.applied_theme = self.config.theme;
            theme::apply(ctx, self.applied_theme);
        }
        // ---- background image ------------------------------------------
        let bg_path = self.config.background_image.trim().to_string();
        if bg_path != self.bg_loaded_path {
            self.bg_loaded_path = bg_path.clone();
            self.bg_texture = if bg_path.is_empty() {
                None
            } else {
                match load_img_texture(ctx, &bg_path) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        self.error = Some(format!("background image not loaded: {e}"));
                        None
                    }
                }
            };
        }
        if self.bg_texture.is_some() {
            if let Some(tex) = &self.bg_texture {
                // Full-window wallpaper on the background layer; panels sit on
                // top with alpha, so the image reads through every section.
                // Panels paint on egui's shared background layer; painting
                // there FIRST (this runs before any panel is created) puts the
                // image underneath everything. A private layer sorted after
                // the panels' layer would cover the UI instead.
                let layer = ctx.layer_painter(egui::LayerId::background());
                layer.image(
                    tex.id(),
                    ctx.screen_rect(),
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
        }
        // Panels go translucent every frame while a background is live, so the
        // slider works immediately instead of only on the next restart.
        let bg_on = self.bg_texture.is_some();
        if bg_on != self.bg_blend_active {
            self.bg_blend_active = bg_on;
            theme::apply(ctx, self.applied_theme);
        }
        // Persist background edits immediately (settings feels broken if a
        // restart silently drops the choice).
        let tab_now = match self.right_tab {
            RightTab::Files => "files",
            RightTab::Preview => "preview",
            RightTab::Plugins => "plugins",
            RightTab::Members => "members",
        };
        if tab_now != self.config.right_panel_tab.trim() {
            self.config.right_panel_tab = tab_now.into();
            let _ = self.config.save();
        }
        if self.file_tree.show_hidden != self.config.show_hidden_files {
            self.config.show_hidden_files = self.file_tree.show_hidden;
            let _ = self.config.save();
        }
        if self.bg_saved_image != self.config.background_image.trim()
            || (self.bg_saved_opacity - self.config.background_opacity).abs() > 0.001
        {
            self.bg_saved_image = self.config.background_image.trim().to_string();
            self.bg_saved_opacity = self.config.background_opacity;
            let _ = self.config.save();
        }
        if bg_on {
            let p = theme::palette_for(self.applied_theme);
            // blend = how much of the image shows through; panels keep the rest.
            let blend = self.config.background_opacity.clamp(0.0, 1.0);
            let alpha = ((1.0 - blend) * 255.0).round() as u8;
            ctx.style_mut(|s| {
                // Selecting text must always be possible; egui copies the
                // selection to the clipboard on its own once these are on.
                s.interaction.selectable_labels = true;
                s.interaction.multi_widget_text_select = true;
                let a = |c: egui::Color32| {
                    egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
                };
                s.visuals.panel_fill = a(p.panel);
                // Popups stay opaque: the model factory and plugin browser
                // must be readable over a bright wallpaper.
                s.visuals.window_fill = p.card;
                s.visuals.faint_bg_color = a(p.card);
                s.visuals.extreme_bg_color = a(p.field);
                s.visuals.code_bg_color = a(p.field);
                s.visuals.widgets.noninteractive.bg_fill = a(p.panel);
                s.visuals.widgets.noninteractive.weak_bg_fill = a(p.panel);
                s.visuals.widgets.inactive.bg_fill = a(p.card);
                s.visuals.widgets.inactive.weak_bg_fill = a(p.card);
                s.visuals.widgets.hovered.bg_fill = a(p.bubble);
                s.visuals.widgets.hovered.weak_bg_fill = a(p.bubble);
            });
        }

        let current_id = self.session.as_ref().map(|s| s.header.id.clone());
        let plugin_line = self.plugin_status_line();
        let active_agents =
            ui::kanban::active_agent_count(&self.swarm, self.busy, &self.chat_subagents);
        let parallel_running = self.parallel_running_count();
        let bg_running = self.bg_running_count();
        let running_ids = self.running_session_ids();
        let approval_ids = self.approval_session_ids();
        let unread_ids = self.unread_session_ids();
        let working_now =
            self.busy || bg_running > 0 || self.swarm.busy() || self.command_busy.is_some();
        let waiting_approval = self.cards.iter().any(|c| c.awaiting_approval());
        let panel_bg = if bg_on {
            ctx.style().visuals.panel_fill
        } else {
            theme::panel()
        };

        // 1. Left Activity Rail (48px, full height).
        let mut rail_action = None;
        let rail_frame = egui::Frame::none()
            .fill(panel_bg)
            .inner_margin(egui::Margin::symmetric(5.0, 4.0));
        show_panel!(
            egui::SidePanel::left("activity-rail")
                .frame(rail_frame)
                .resizable(false)
                .exact_width(48.0),
            |ui| {
                rail_action = ui::rail::show(
                    ui,
                    &RailState {
                        logo: self.logo.as_ref(),
                        working: working_now,
                        sidebar_open: self.sidebar_open,
                        in_settings: self.view == View::Settings,
                        in_memory: self.view == View::Memory,
                        in_skills: self.view == View::Skills,
                        in_cron: self.view == View::Cron,
                        in_channels: self.view == View::Channels,
                        in_images: self.view == View::Images,
                        workspace_mode: self.workspace_mode,
                        right_panel: self.right_panel,
                        right_tab: self.right_tab,
                        kanban_open: self.kanban.open,
                        active_agents,
                        pinned_skills_count: self.config.pinned_skills.len(),
                        active_crons_count: self.cron_studio.active_count(),
                        configured_channels_count: self.channels_hub.configured_count(),
                        plugin_ok: self.mcp_failures.is_empty(),
                        theme: self.config.theme,
                    },
                );
            }
        );
        if let Some(action) = rail_action {
            match action {
                RailAction::ToggleSidebar => self.toggle_sidebar(),
                RailAction::Select(RailDestination::Chats) => {
                    if self.view != View::Chat || self.workspace_mode != WorkspaceMode::Chat {
                        self.view = View::Chat;
                        self.workspace_mode = WorkspaceMode::Chat;
                        if !self.sidebar_open {
                            self.toggle_sidebar();
                        }
                    } else {
                        self.toggle_sidebar();
                    }
                }
                RailAction::Select(RailDestination::Code) => {
                    self.view = View::Chat;
                    self.workspace_mode = if self.workspace_mode == WorkspaceMode::Split {
                        WorkspaceMode::Code
                    } else {
                        WorkspaceMode::Split
                    };
                    self.editor.focus_active();
                }
                RailAction::Select(RailDestination::Plan) => {
                    self.view = View::Chat;
                    self.workspace_mode = WorkspaceMode::Plan;
                }
                RailAction::Select(RailDestination::Agents) => {
                    if self.right_panel && self.right_tab == RightTab::Members {
                        self.kanban.open = !self.kanban.open;
                    } else {
                        self.right_panel = true;
                        self.right_tab = RightTab::Members;
                    }
                }
                RailAction::Select(RailDestination::Plugins) => {
                    if self.right_panel && self.right_tab == RightTab::Plugins {
                        self.right_panel = false;
                    } else {
                        self.right_panel = true;
                        self.right_tab = RightTab::Plugins;
                    }
                }
                RailAction::Select(RailDestination::Memory) => {
                    if self.view == View::Memory {
                        self.view = View::Chat;
                    } else {
                        self.memory_studio.reload();
                        self.view = View::Memory;
                    }
                }
                RailAction::Select(RailDestination::Skills) => {
                    if self.view == View::Skills {
                        self.view = View::Chat;
                    } else {
                        let wd = self.workspace_dir();
                        self.skills_studio.reload(Some(&wd));
                        self.view = View::Skills;
                    }
                }
                RailAction::Select(RailDestination::Cron) => {
                    if self.view == View::Cron {
                        self.view = View::Chat;
                    } else {
                        self.cron_studio.reload();
                        self.channels_hub.reload();
                        self.view = View::Cron;
                    }
                }
                RailAction::Select(RailDestination::Channels) => {
                    if self.view == View::Channels {
                        self.view = View::Chat;
                    } else {
                        self.channels_hub.reload();
                        self.view = View::Channels;
                    }
                }
                RailAction::Select(RailDestination::Images) => {
                    if self.view == View::Images {
                        self.view = View::Chat;
                    } else {
                        self.image_studio.reload();
                        self.probe_local_sdxs_async();
                        self.view = View::Images;
                    }
                }
                RailAction::ToggleSettings => {
                    self.view = match self.view {
                        View::Settings => View::Chat,
                        _ => View::Settings,
                    };
                }
                RailAction::SelectTheme(choice) => {
                    self.select_theme(choice);
                    if self.config.theme != self.applied_theme {
                        self.applied_theme = self.config.theme;
                        theme::apply(ctx, self.applied_theme);
                        ctx.request_repaint();
                    }
                }
            }
        }

        // 2. Bottom Status Strip (26px, spans cleanly from right of Rail to right edge).
        let (chrome_state, chrome_tip) = {
            let chrome_cfg = self.plugins.mcp.get("aura_chrome");
            let chrome_tools = self
                .mcp_tool_counts
                .get("aura_chrome")
                .copied()
                .unwrap_or(0);
            let chrome_connecting = self.mcp_connecting.contains("aura_chrome");
            let chrome_err = self.mcp_errors.get("aura_chrome");
            match (chrome_cfg, chrome_connecting, chrome_err) {
                (Some(cfg), true, _) if cfg.enabled => (
                    ChromeChipState::Connecting,
                    "Connecting aura_chrome MCP bridge (ws://127.0.0.1:7341)".to_string(),
                ),
                (Some(cfg), false, Some(err)) if cfg.enabled => (
                    ChromeChipState::Error,
                    format!("aura_chrome error: {err}\nClick to reconnect"),
                ),
                (Some(cfg), false, None) if cfg.enabled && chrome_tools > 0 => (
                    ChromeChipState::Connected(chrome_tools),
                    "Aura for Chrome MCP bridge connected — click to open Plugins".to_string(),
                ),
                _ => (
                    ChromeChipState::Disconnected,
                    "Click to enable Aura for Chrome MCP control".to_string(),
                ),
            }
        };
        let mut status_action = None;
        let active_target = self.config.active_target_profile();
        let target_label = active_target.target.status_label();
        let target_is_local = active_target.target.is_local_direct();
        let active_permission = self.config.effective_permission();
        let status_frame = egui::Frame::none()
            .fill(panel_bg)
            .inner_margin(egui::Margin::symmetric(10.0, 3.0));
        show_panel!(
            egui::TopBottomPanel::bottom("status-strip")
                .exact_height(26.0)
                .frame(status_frame),
            |ui| {
                status_action = ui::statusbar::show(
                    ui,
                    &StatusBarState {
                        waiting_approval,
                        busy: self.busy,
                        parallel_running,
                        bg_running,
                        target_label: &target_label,
                        target_is_local,
                        permission: active_permission,
                        targets_open: self.targets_modal.open,
                        command_busy: self.command_busy.as_deref(),
                        has_error: self.error.is_some(),
                        tool_count: self.registry.len(),
                        plugin_status: &plugin_line,
                        plugin_ok: self.mcp_failures.is_empty(),
                        chrome: chrome_state,
                        chrome_tip: &chrome_tip,
                        kanban_open: self.kanban.open,
                        active_agents,
                        terminal_open: self.terminal.open,
                        terminal_tabs: self.terminal.sessions.len(),
                    },
                );
            }
        );
        if let Some(act) = status_action {
            match act {
                StatusBarAction::OpenPlugins => {
                    self.right_panel = true;
                    self.right_tab = RightTab::Plugins;
                }
                StatusBarAction::ToggleTargets => {
                    if self.targets_modal.open {
                        self.targets_modal.open = false;
                    } else {
                        let active_id = self.config.active_target.clone();
                        let targets = self.config.targets.clone();
                        self.targets_modal.open_for(&active_id, &targets);
                    }
                }
                StatusBarAction::ToggleChrome => self.toggle_chrome_bridge(),
                StatusBarAction::ToggleKanban => self.kanban.open = !self.kanban.open,
                StatusBarAction::ToggleTerminal => {
                    let cwd = self.workspace_dir();
                    self.terminal.toggle_drawer(&cwd);
                    if self.terminal.open && self.view != View::Chat {
                        self.view = View::Chat;
                    }
                }
            }
        }

        // 3. Collapsible Conversations Sidebar (Ctrl+\).
        if self.sidebar_open {
            let mut sidebar_action = None;
            let sidebar_frame = egui::Frame::none()
                .fill(panel_bg)
                .inner_margin(egui::Margin::symmetric(10.0, 8.0));
            show_panel!(
                egui::SidePanel::left("sidebar")
                    .frame(sidebar_frame)
                    .resizable(true)
                    .default_width(240.0)
                    .width_range(196.0..=320.0),
                |ui| {
                    sidebar_action = panel_contents(ui, |ui| ui::sidebar::show(
                        ui,
                        &mut SidebarState {
                            sessions: &self.sessions,
                            cli_sessions: &self.cli_sessions,
                            source_filter: &mut self.source_filter,
                            current_id: current_id.as_deref(),
                            search_query: &mut self.session_query,
                            running_ids: &running_ids,
                            approval_ids: &approval_ids,
                            unread_ids: &unread_ids,
                        },
                    ));
                }
            );
            if let Some(action) = sidebar_action {
                self.handle_sidebar(action);
            }
        }

        // Right-hand panel: one box, four tabs — the file tree, the artifact
        // preview of whatever is being built, the curated plugin browser, and
        // the Members crew.
        if self.right_panel {
            let mut close_right = false;
            let mut swarm_action = None;
            let mut right_browser_action = None;
            let mut right_reconnect = false;
            let mut right_check_mcp = false;
            let mut right_import_aura = false;
            let mut right_disable_failing = false;
            let mut right_remove_server: Option<String> = None;
            let mut file_action: Option<FileTreeAction> = None;
            let configured: Vec<String> = self.plugins.mcp.keys().cloned().collect();
            let mut tab = self.right_tab;
            let project_root = self.file_tree.root.clone();
            let right_frame = egui::Frame::none()
                .fill(if bg_on {
                    ctx.style().visuals.panel_fill
                } else {
                    theme::panel()
                })
                .inner_margin(egui::Margin::symmetric(10.0, 8.0));
            show_panel!(egui::SidePanel::right("right-panel")
                .frame(right_frame)
                .resizable(true)
                .default_width(304.0)
                .width_range(180.0..=620.0),
                |ui| panel_contents(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui::segmented_tabs(
                            ui,
                            &mut tab,
                            &[
                                (RightTab::Files, "Files"),
                                (RightTab::Preview, "Preview"),
                                (RightTab::Plugins, "Plugins"),
                                (RightTab::Members, "Agents"),
                            ],
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::ghost_button(ui, "✕")
                                .on_hover_text("Hide inspector — bring it back from the top bar or Ctrl+B")
                                .clicked()
                            {
                                close_right = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    match tab {
                        RightTab::Files => {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if let Some(act) = self.file_tree.show(ui) {
                                        file_action = Some(act);
                                    }
                                });
                        }
                        RightTab::Preview => {
                            ui::preview::show(ui, ctx, &mut self.preview, &project_root);
                        }
                        RightTab::Plugins => {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if ui::ghost_button(ui, "↗ Pop out")
                                            .on_hover_text("Open standalone Add a plugin window")
                                            .clicked()
                                        {
                                            self.show_browser = true;
                                        }
                                        if ui::ghost_button(ui, "Import mcp.json")
                                            .on_hover_text("Import servers configured in ~/.aura/mcp.json")
                                            .clicked()
                                        {
                                            right_import_aura = true;
                                        }
                                        if !self.mcp_errors.is_empty()
                                            && ui::clickable_pill(ui, "Disable failing", theme::warn(), false)
                                                .on_hover_text("Turn off failing MCP servers")
                                                .clicked()
                                        {
                                            right_disable_failing = true;
                                        }
                                        if ui.add_enabled(self.mcp_rx.is_none(), egui::Button::new("Check enabled")).clicked() {
                                            right_check_mcp = true;
                                        }
                                        if ui::ghost_button(ui, "↻ Reconnect").clicked() {
                                            right_reconnect = true;
                                        }
                                    });
                                    ui.add_space(4.0);
                                    if !self.plugins.mcp.is_empty() {
                                        let enabled_cnt =
                                            self.plugins.mcp.values().filter(|s| s.enabled).count();
                                        let tools_total: usize = self.mcp_tool_counts.values().sum();
                                        egui::CollapsingHeader::new(
                                            egui::RichText::new(format!(
                                                "MCP Patchbay  ·  {enabled_cnt}/{} enabled · {tools_total} tools",
                                                self.plugins.mcp.len(),
                                            ))
                                            .color(theme::text_secondary())
                                            .strong()
                                            .size(12.0),
                                        )
                                        .default_open(true)
                                        .show(ui, |ui| {
                                            let mut toggled = false;
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            for (name, srv) in self.plugins.mcp.iter_mut() {
                                                let is_conn = self.mcp_connecting.contains(name);
                                                let err = self.mcp_errors.get(name);
                                                let tools = self.mcp_tool_counts.get(name).copied();
                                                let status_color = if !srv.enabled {
                                                    theme::faint()
                                                } else if err.is_some() {
                                                    theme::danger()
                                                } else if is_conn {
                                                    theme::warn()
                                                } else if tools.is_some() {
                                                    theme::ok()
                                                } else {
                                                    theme::dim()
                                                };
                                                let badge = if !srv.enabled {
                                                    "off".to_string()
                                                } else if is_conn {
                                                    "booting".to_string()
                                                } else if err.is_some() {
                                                    "error".to_string()
                                                } else if let Some(t) = tools {
                                                    format!("{t}t")
                                                } else {
                                                    "standby".to_string()
                                                };
                                                egui::Frame::none()
                                                    .fill(theme::card())
                                                    .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                                                    .rounding(egui::Rounding::same(6.0))
                                                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                                    .show(ui, |ui| {
                                                        let row_w = ui.available_width();
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(row_w, 22.0),
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |ui| {
                                                                // Controls first, so a long name can only
                                                                // truncate and never widen the panel.
                                                                if ui
                                                                    .add(
                                                                        egui::Button::new(
                                                                            egui::RichText::new("✕")
                                                                                .color(theme::dim())
                                                                                .size(10.5),
                                                                        )
                                                                        .frame(false),
                                                                    )
                                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                                    .on_hover_text("Remove server")
                                                                    .clicked()
                                                                {
                                                                    right_remove_server = Some(name.clone());
                                                                }
                                                                ui::pill_badge(ui, &badge, status_color);
                                                                let mode_lbl = match srv.startup {
                                                                    harness_core::config::McpStartup::Always => "always",
                                                                    harness_core::config::McpStartup::Auto => "auto",
                                                                };
                                                                if ui::clickable_pill(
                                                                    ui,
                                                                    mode_lbl,
                                                                    theme::text_secondary(),
                                                                    srv.startup == harness_core::config::McpStartup::Always,
                                                                )
                                                                .on_hover_text("Toggle startup mode: auto (on demand) vs always")
                                                                .clicked()
                                                                {
                                                                    srv.startup = match srv.startup {
                                                                        harness_core::config::McpStartup::Auto => harness_core::config::McpStartup::Always,
                                                                        harness_core::config::McpStartup::Always => harness_core::config::McpStartup::Auto,
                                                                    };
                                                                    toggled = true;
                                                                }
                                                                let remain = ui.available_width().max(24.0);
                                                                ui.allocate_ui_with_layout(
                                                                    egui::vec2(remain, 20.0),
                                                                    egui::Layout::left_to_right(egui::Align::Center),
                                                                    |ui| {
                                                                        if ui.checkbox(&mut srv.enabled, "").changed() {
                                                                            toggled = true;
                                                                        }
                                                                        let (dot_r, _) = ui.allocate_exact_size(
                                                                            egui::vec2(7.0, 7.0),
                                                                            egui::Sense::hover(),
                                                                        );
                                                                        ui.painter().circle_filled(dot_r.center(), 3.0, status_color);
                                                                        let lbl = ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(name)
                                                                                    .color(if srv.enabled { theme::text() } else { theme::dim() })
                                                                                    .monospace()
                                                                                    .size(12.0),
                                                                            )
                                                                            .truncate(),
                                                                        );
                                                                        if let Some(e) = err {
                                                                            lbl.on_hover_text(e);
                                                                        }
                                                                    },
                                                                );
                                                            },
                                                        );
                                                    });
                                            }
                                            if toggled {
                                                right_reconnect = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                    right_browser_action = ui::plugin_browser::show(
                                        ui,
                                        &mut BrowserState {
                                            query: &mut self.catalog_query,
                                            category: &mut self.catalog_category,
                                            line: &mut self.browser_line,
                                            available: &self.available,
                                            configured: &configured,
                                            online: &self.online,
                                            directory: &self.directory,
                                        },
                                    );
                                });
                        }
                        RightTab::Members => {
                            let catalog = self
                                .model_factory
                                .all_known_models(&self.config.custom_providers);
                            swarm_action = ui::members::show(
                                ui,
                                &mut self.swarm,
                                &mut self.crew_task,
                                &mut self.config,
                                &catalog,
                            );
                        }
                    }
                }));
            self.right_tab = tab;
            if right_check_mcp {
                self.apply_settings(crate::SettingsAction::CheckMcp, ctx);
            }
            if close_right {
                self.right_panel = false;
            }
            if right_import_aura {
                self.import_aura_mcp();
            }
            if right_disable_failing {
                self.disable_failing_mcp();
            }
            if let Some(name) = right_remove_server {
                self.apply_settings(crate::SettingsAction::RemoveServer(name), ctx);
            } else if right_reconnect {
                let _ = self.plugins.save();
                self.reconnect();
            }
            if let Some(act) = right_browser_action {
                self.apply_browser_action(act, ctx);
            }
            if self.file_tree.root_changed {
                self.file_tree.root_changed = false;
                self.config.project_root = self.file_tree.root.display().to_string();
                let _ = self.config.save();
                self.preview.force_rescan(&self.file_tree.root.clone());
            }
            match file_action {
                Some(FileTreeAction::OpenInEditor(p)) => {
                    if let Err(e) = self.editor.open_file(&p) {
                        self.editor.set_status(e, true);
                    }
                    if self.workspace_mode == WorkspaceMode::Chat {
                        self.workspace_mode = WorkspaceMode::Split;
                    }
                    self.view = View::Chat;
                }
                Some(FileTreeAction::MentionInChat(p)) => {
                    let hint = format!("@{}", p.display());
                    if self.draft.is_empty() {
                        self.draft.push_str(&hint);
                    } else {
                        self.draft.push_str(&format!(" {}", hint));
                    }
                    if !self.workspace_mode.has_chat() {
                        self.workspace_mode = WorkspaceMode::Split;
                    }
                    self.view = View::Chat;
                    self.focus_composer = true;
                }
                Some(FileTreeAction::OpenTerminal(dir)) => {
                    let cwd = self.workspace_dir();
                    self.terminal.cd_active(&dir, &cwd);
                    self.view = View::Chat;
                }
                None => {}
            }
            match swarm_action {
                Some(ui::members::SwarmAction::Run) => self.run_swarm(ctx),
                Some(ui::members::SwarmAction::Stop) => self.swarm.reset(),
                Some(ui::members::SwarmAction::SaveConfig) => {
                    if let Err(e) = self.config.save() {
                        self.error = Some(format!("could not save agent config: {e}"));
                    }
                }
                Some(ui::members::SwarmAction::SendToChat(text)) => {
                    if !self.draft.trim().is_empty() {
                        self.draft.push_str("\n\n");
                    }
                    self.draft.push_str(&text);
                    self.view = View::Chat;
                    self.focus_composer = true;
                }
                Some(ui::members::SwarmAction::OpenKanban) => {
                    self.kanban.open = true;
                }
                None => {}
            }
        }

        // Composer (hidden in settings and pure Code mode so editor gets full height).
        if self.view == View::Chat && self.workspace_mode.has_chat() {
            let mut composer_action = None;
            let mut palette_action = None;
            let composer_frame = egui::Frame::none()
                .fill(if bg_on {
                    ctx.style().visuals.panel_fill
                } else {
                    theme::bg()
                })
                .inner_margin(egui::Margin {
                    left: 16.0,
                    right: 16.0,
                    top: 6.0,
                    bottom: 12.0,
                });
            show_panel!(egui::TopBottomPanel::bottom("composer")
                .show_separator_line(false)
                .frame(composer_frame),
                |ui| {
                    let avail = ui.available_width();
                    let col_w = avail.min(860.0);
                    let side = ((avail - col_w) * 0.5).max(0.0);
                    ui.horizontal(|ui| {
                        if side > 0.5 {
                            ui.add_space(side);
                        }
                        ui.allocate_ui_with_layout(
                            egui::vec2(col_w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                palette_action =
                                    ui::palette::show(ui, &mut self.palette, &mut self.draft);
                                let recording_secs = self.recording_secs();
                                composer_action = ui::input::show(
                                    ui,
                                    &mut ComposerState {
                                        draft: &mut self.draft,
                                        attachments: &self.attachments,
                                        model: &mut self.model,
                                        effort: &mut self.effort,
                                        selected_model: if self.config.model_id.trim().is_empty() {
                                            None
                                        } else {
                                            Some(self.config.model_id.trim().to_string())
                                        },
                                        busy: self.busy,
                                        tool_count: self.registry.len(),
                                        voice: self.voice_status,
                                        recording_secs,
                                        request_focus: std::mem::take(&mut self.focus_composer),
                                    },
                                );
                                if let Some(note) = self.status.clone() {
                                    ui.add_space(4.0);
                                    let mut dismiss_note = false;
                                    egui::Frame::none()
                                        .fill(theme::badge_fill(theme::ok()))
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            theme::badge_stroke(theme::ok()),
                                        ))
                                        .rounding(egui::Rounding::same(6.0))
                                        .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&note)
                                                        .color(theme::ok())
                                                        .size(11.5),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    egui::RichText::new("✕")
                                                                        .color(theme::ok())
                                                                        .size(10.5),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .clicked()
                                                        {
                                                            dismiss_note = true;
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    if dismiss_note {
                                        self.status = None;
                                    }
                                }
                                if let Some(err) = self.error.clone() {
                                    ui.add_space(4.0);
                                    let mut dismiss = false;
                                    egui::Frame::none()
                                        .fill(theme::badge_fill(theme::danger()))
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            theme::badge_stroke(theme::danger()),
                                        ))
                                        .rounding(egui::Rounding::same(6.0))
                                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&err)
                                                            .color(theme::danger())
                                                            .size(12.0),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    egui::RichText::new("✕")
                                                                        .color(theme::danger())
                                                                        .size(11.0),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .on_hover_text("Dismiss error")
                                                            .clicked()
                                                        {
                                                            dismiss = true;
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    if dismiss {
                                        self.error = None;
                                    }
                                }
                            },
                        );
                    });
                });

            match composer_action {
                Some(ComposerAction::Send) => self.send(ctx),
                Some(ComposerAction::Stop) => self.stop(),
                Some(ComposerAction::Attach) => self.attach_files(),
                Some(ComposerAction::RemoveAttachment(i)) => self.remove_attachment(i),
                Some(ComposerAction::OpenModelFactory) => self.open_model_factory(),
                Some(ComposerAction::ToggleMic) => self.toggle_mic(ctx),
                None => {}
            }

            match palette_action {
                Some(ui::palette::PaletteAction::Run(command)) => {
                    self.draft.clear();
                    self.palette.open = false;
                    self.run_command(ctx, &command);
                }
                Some(ui::palette::PaletteAction::Fill(_)) => {
                    self.palette.open = false;
                    self.focus_composer = true;
                }
                None => {}
            }
        }

        // 5. Calm 38px Workspace Header Bar.
        let root_name = self
            .file_tree
            .root
            .canonicalize()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| self.file_tree.root.display().to_string());
        let root_full = self.file_tree.root.display().to_string();
        let header_title = match self.view {
            View::Settings => "Workspace Settings",
            View::Memory => "Memory & Standing Rules Studio",
            View::Skills => "Reusable Skills Studio",
            View::Cron => "Automations & Cron Studio",
            View::Channels => "Unified Channels Hub",
            View::Images => "Image Generation & Editing Studio",
            View::Chat => self
                .session
                .as_ref()
                .map(|s| s.header.title.trim())
                .filter(|t| !t.is_empty())
                .unwrap_or("New chat"),
        };
        let blank_slate = self.is_blank_slate();
        let mut top_action = None;
        let top_frame = egui::Frame::none()
            .fill(panel_bg)
            .inner_margin(egui::Margin::symmetric(14.0, 6.0));
        show_panel!(
            egui::TopBottomPanel::top("workspace-topbar")
                .exact_height(38.0)
                .frame(top_frame),
            |ui| {
                top_action = ui::topbar::show(
                    ui,
                    &TopBarState {
                        in_chat_view: self.view == View::Chat,
                        workspace_mode: self.workspace_mode,
                        editor_tab_count: self.editor.buffers.len(),
                        root_name: &root_name,
                        root_full: &root_full,
                        title: header_title,
                        right_panel: self.right_panel,
                        blank_slate,
                        profiles: &self.config.profiles,
                        active_profile_id: &self.config.active_profile,
                        waiting_approval,
                        command_busy: self.command_busy.as_deref(),
                        has_error: self.error.is_some(),
                    },
                );
            }
        );
        if let Some(act) = top_action {
            match act {
                TopBarAction::SetWorkspaceMode(mode) => {
                    self.workspace_mode = mode;
                    if self.workspace_mode.has_editor() {
                        self.editor.focus_active();
                    }
                }
                TopBarAction::OpenFiles => {
                    self.right_panel = true;
                    self.right_tab = RightTab::Files;
                }
                TopBarAction::ToggleInspector => {
                    self.right_panel = !self.right_panel;
                }
                TopBarAction::ToggleBlankSlate => {
                    self.toggle_blank_slate();
                }
                TopBarAction::SelectProfile(id) => {
                    self.apply_profile(&id);
                }
            }
        }

        let mut settings_action = None;
        let mut memory_action = None;
        let mut skills_action = None;
        let mut cron_action = None;
        let mut channels_action = None;
        let mut image_action = None;
        let mut exit_blank_slate = false;
        let mut chat_action = None;
        let mut editor_action = EditorAction::None;
        let mut planner_action = PlannerAction::None;
        let mut term_action = TerminalAction::None;
        let workspace_dir = self.workspace_dir();
        let tight_ide = matches!(
            self.view,
            View::Memory | View::Skills | View::Cron | View::Channels | View::Images
        )
            || (self.view == View::Chat
                && (self.workspace_mode.has_editor()
                    || self.workspace_mode.is_plan()
                    || self.terminal.open));
        let central_frame = egui::Frame::central_panel(&ctx.style())
            .fill(if bg_on {
                ctx.style().visuals.panel_fill
            } else {
                theme::bg()
            })
            .inner_margin(if tight_ide {
                egui::Margin::ZERO
            } else {
                egui::Margin::symmetric(16.0, 10.0)
            });
        show_panel!(egui::CentralPanel::default()
            .frame(central_frame),
            |ui| { match self.view {
            View::Chat => {
                if self.terminal.open && self.terminal.maximized {
                    term_action = ui::terminal::show(ui, &mut self.terminal, &workspace_dir);
                } else {
                    if self.terminal.open {
                        let max_drawer = (ui.available_height() - 140.0).max(160.0);
                        let resp = egui::TopBottomPanel::bottom("terminal-drawer")
                            .resizable(true)
                            .default_height(self.terminal.drawer_height.min(max_drawer))
                            .height_range(130.0..=max_drawer)
                            .frame(egui::Frame::none().inner_margin(egui::Margin::ZERO))
                            .show_inside(ui, |ui| {
                                term_action =
                                    ui::terminal::show(ui, &mut self.terminal, &workspace_dir);
                            });
                        self.terminal.drawer_height = resp.response.rect.height();
                    }

                    let messages: &[Message] = self
                        .session
                        .as_ref()
                        .map(|s| s.messages.as_slice())
                        .unwrap_or(&[]);

                    match self.workspace_mode {
                        WorkspaceMode::Chat => {
                            let chat_margin = if tight_ide {
                                egui::Margin::symmetric(16.0, 10.0)
                            } else {
                                egui::Margin::ZERO
                            };
                            egui::Frame::none()
                                .inner_margin(chat_margin)
                                .show(ui, |ui| {
                                    if blank_slate {
                                        let violet = theme::quad_colors()[3];
                                        let max_w = ui.available_width().min(860.0);
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(max_w, 0.0),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                egui::Frame::none()
                                                    .fill(theme::badge_fill(violet))
                                                    .stroke(egui::Stroke::new(
                                                        1.0_f32,
                                                        theme::badge_stroke(violet),
                                                    ))
                                                    .rounding(egui::Rounding::same(7.0))
                                                    .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                                                    .show(ui, |ui| {
                                                        let row_w = ui.available_width().max(120.0);
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(row_w, 20.0),
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if ui::ghost_button(ui, "Exit")
                                                                    .clicked()
                                                                {
                                                                    exit_blank_slate = true;
                                                                }
                                                                let rem =
                                                                    ui.available_width().max(60.0);
                                                                ui.allocate_ui_with_layout(
                                                                    egui::vec2(rem, 20.0),
                                                                    egui::Layout::left_to_right(
                                                                        egui::Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        ui.label(
                                                                            egui::RichText::new(
                                                                                "◇ BLANK SLATE",
                                                                            )
                                                                            .color(violet)
                                                                            .strong()
                                                                            .size(11.0),
                                                                        );
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(
                                                                                    "Clean room — AURA.md, memory & skills isolated",
                                                                                )
                                                                                .color(theme::text_secondary())
                                                                                .size(11.2),
                                                                            )
                                                                            .truncate(),
                                                                        );
                                                                    },
                                                                );
                                                            },
                                                        );
                                                    });
                                            },
                                        );
                                        ui.add_space(6.0);
                                    }
                                    chat_action = ui::chat::show(
                                        ui,
                                        &mut ChatState {
                                            messages,
                                            live: &self.live,
                                            steps: &self.live_steps,
                                            cards: &self.cards,
                                            busy: self.busy,
                                            cache: &mut self.md_cache,
                                            images: &mut self.image_cache,
                                            notes: &self.notes,
                                            logo: self.logo.as_ref(),
                                        },
                                    );
                                });
                        }
                        WorkspaceMode::Code => {
                            editor_action = ui::editor::show(
                                ui,
                                &mut self.editor,
                                &workspace_dir,
                                term_focused,
                            );
                        }
                        WorkspaceMode::Plan => {
                            planner_action = ui::planner::show(
                                ui,
                                &mut self.planner,
                                &workspace_dir,
                                self.terminal.open,
                                term_focused,
                            );
                        }
                        WorkspaceMode::Split => {
                            let avail_w = ui.available_width();
                            if avail_w >= 760.0 {
                                egui::SidePanel::left("code-split-pane")
                                    .resizable(true)
                                    .default_width((avail_w * 0.54).max(360.0))
                                    .width_range(280.0..=(avail_w - 260.0).max(300.0))
                                    .frame(egui::Frame::none().inner_margin(egui::Margin::ZERO))
                                    .show_inside(ui, |ui| {
                                        editor_action = ui::editor::show(
                                            ui,
                                            &mut self.editor,
                                            &workspace_dir,
                                            term_focused,
                                        );
                                    });
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                    .show(ui, |ui| {
                                        chat_action = ui::chat::show(
                                            ui,
                                            &mut ChatState {
                                                messages,
                                                live: &self.live,
                                                steps: &self.live_steps,
                                                cards: &self.cards,
                                                busy: self.busy,
                                                cache: &mut self.md_cache,
                                                images: &mut self.image_cache,
                                                notes: &self.notes,
                                                logo: self.logo.as_ref(),
                                            },
                                        );
                                    });
                            } else {
                                let top_h = (ui.available_height() * 0.48).max(160.0);
                                egui::TopBottomPanel::top("code-split-top")
                                    .resizable(true)
                                    .default_height(top_h)
                                    .frame(egui::Frame::none().inner_margin(egui::Margin::ZERO))
                                    .show_inside(ui, |ui| {
                                        editor_action = ui::editor::show(
                                            ui,
                                            &mut self.editor,
                                            &workspace_dir,
                                            term_focused,
                                        );
                                    });
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                    .show(ui, |ui| {
                                        chat_action = ui::chat::show(
                                            ui,
                                            &mut ChatState {
                                                messages,
                                                live: &self.live,
                                                steps: &self.live_steps,
                                                cards: &self.cards,
                                                busy: self.busy,
                                                cache: &mut self.md_cache,
                                                images: &mut self.image_cache,
                                                notes: &self.notes,
                                                logo: self.logo.as_ref(),
                                            },
                                        );
                                    });
                            }
                        }
                    }
                }
            }
            View::Memory => {
                memory_action = ui::memory::show(ui, &mut self.memory_studio);
            }
            View::Skills => {
                skills_action = ui::skills::show(
                    ui,
                    &mut self.skills_studio,
                    &self.config.pinned_skills,
                    &self.config.disabled_skills,
                    self.session.is_some(),
                );
            }
            View::Cron => {
                let specs = self.channels_hub.notify_specs();
                cron_action = ui::cron::show(ui, &mut self.cron_studio, &specs);
            }
            View::Channels => {
                let has_reply = self.last_assistant_reply().is_some();
                channels_action = ui::channels::show(ui, &mut self.channels_hub, has_reply);
            }
            View::Images => {
                image_action = ui::images::show(ui, &mut self.image_studio);
            }
            View::Settings => {
                let catalog = self
                    .model_factory
                    .all_known_models(&self.config.custom_providers);
                let cmd_tools: Vec<String> = self
                    .plugins
                    .cmd
                    .iter()
                    .map(|(name, tool)| format!("{name} — {}", tool.command))
                    .collect();
                settings_action = ui::settings::show(
                    ui,
                    &mut SettingsState {
                        config: &mut self.config,
                        plugins: &mut self.plugins,
                        key_input: &mut self.key_input,
                        key_present: self.api_key.is_some(),
                        codex_login_pending: self.codex_login.is_some(),
                        codex_login_status: &self.codex_login_status,
                        mcp_status: &self.mcp_status,
                        mcp_errors: &self.mcp_errors,
                        cmd_tools: &cmd_tools,
                        tool_count: self.registry.len(),
                        catalog: &catalog,
                    },
                );
            }
        }
        });

        match chat_action {
            Some(ChatAction::Approve(id)) => self.decide(&id, Approval::Approve),
            Some(ChatAction::Reject(id)) => self.decide(&id, Approval::Reject),
            Some(ChatAction::Speak(text)) => self.speak(text, ctx),
            Some(ChatAction::OpenAgentCrew) => {
                self.kanban.open = true;
            }
            Some(ChatAction::OpenSkillsStudio) => {
                self.view = View::Skills;
            }
            Some(ChatAction::OpenPlanStudio) => {
                self.view = View::Chat;
                self.workspace_mode = WorkspaceMode::Plan;
            }
            Some(ChatAction::QuickAction(QuickAction::OpenModelFactory)) => {
                self.open_model_factory();
            }
            Some(ChatAction::QuickAction(QuickAction::OpenPalette)) => {
                self.palette.open = true;
                self.palette.selected = 0;
                if self.draft.trim().is_empty() {
                    self.draft = "/".to_string();
                }
                self.focus_composer = true;
            }
            Some(ChatAction::QuickAction(QuickAction::OpenPlugins)) => {
                self.right_panel = true;
                self.right_tab = RightTab::Plugins;
            }
            Some(ChatAction::QuickAction(QuickAction::OpenPlan)) => {
                self.view = View::Chat;
                self.workspace_mode = WorkspaceMode::Plan;
            }
            None => {}
        }
        match term_action {
            TerminalAction::AskAi(snippet) => {
                if !self.draft.trim().is_empty() {
                    self.draft.push_str("\n\n");
                }
                self.draft.push_str(&snippet);
                if self.workspace_mode == WorkspaceMode::Code {
                    self.workspace_mode = WorkspaceMode::Split;
                }
                self.terminal.maximized = false;
                self.terminal.terminal_focused = false;
                self.focus_composer = true;
            }
            TerminalAction::None => {}
        }
        match editor_action {
            EditorAction::SavedFile(saved_path) => {
                if let Some(parent) = saved_path.parent() {
                    self.file_tree.expanded.insert(parent.to_path_buf());
                }
                self.preview.force_rescan(&workspace_dir);
            }
            EditorAction::RequestOpenDialog => {
                self.editor_open_dialog();
            }
            EditorAction::RequestSaveDialog { close_tab_after } => {
                self.editor_save_as_dialog(close_tab_after);
            }
            EditorAction::AskAi(snippet) => {
                if !self.draft.trim().is_empty() {
                    self.draft.push_str("\n\n");
                }
                self.draft.push_str(&snippet);
                if self.workspace_mode == WorkspaceMode::Code {
                    self.workspace_mode = WorkspaceMode::Split;
                }
                self.focus_composer = true;
            }
            EditorAction::None => {}
        }
        match planner_action {
            PlannerAction::ToggleTerminal => {
                if self.terminal.open {
                    self.terminal.open = false;
                    self.terminal.maximized = false;
                } else {
                    self.terminal.ensure_tab(&workspace_dir);
                    self.terminal.open = true;
                    self.terminal.maximized = false;
                }
            }
            PlannerAction::SendToChat(prompt) => {
                if !self.draft.trim().is_empty() {
                    self.draft.push_str("\n\n");
                }
                self.draft.push_str(&prompt);
                self.view = View::Chat;
                self.workspace_mode = WorkspaceMode::Chat;
                self.focus_composer = true;
            }
            PlannerAction::SendToTerminal(cmd) => {
                self.terminal.ensure_tab(&workspace_dir);
                self.terminal.open = true;
                if let Some(sess) = self.terminal.active_session() {
                    sess.write_bytes(cmd.as_bytes());
                }
            }
            PlannerAction::PreviewVoice(script) => {
                self.speak(script, ctx);
            }
            PlannerAction::Dispatch {
                target,
                title,
                markdown,
                spoken_script,
                include_written,
                include_voice,
            } => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.planner.dispatching = true;
                self.planner.banner = None;
                self.planner.dispatch_rx = Some(rx);
                let http = self.http.clone();
                let ctx_clone = ctx.clone();
                self.rt.spawn(async move {
                    let rep = ui::planner::dispatch_plan_async(
                        http,
                        target,
                        title,
                        markdown,
                        spoken_script,
                        include_written,
                        include_voice,
                    )
                    .await;
                    let _ = tx.send(rep);
                    ctx_clone.request_repaint();
                });
            }
            PlannerAction::None => {}
        }
        if exit_blank_slate {
            self.toggle_blank_slate();
        }
        if let Some(action) = memory_action {
            self.handle_memory_action(action);
        }
        if let Some(action) = skills_action {
            self.handle_skills_action(action);
        }
        if let Some(action) = cron_action {
            self.handle_cron_action(action);
        }
        if let Some(action) = channels_action {
            self.handle_channels_action(action);
        }
        if let Some(action) = image_action {
            self.handle_image_studio_action(action);
        }
        if let Some(action) = settings_action {
            self.apply_settings(action, ctx);
        }

        // Rename conversation: opened by right-clicking a chat in the sidebar.
        if let Some(id) = self.renaming.clone() {
            let mut open = true;
            egui::Window::new("Rename chat")
                .open(&mut open)
                .default_width(320.0)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    let response = crate::ui::text_edit(
                        ui,
                        &mut self.rename_buf,
                        crate::ui::TextEditSpec::singleline().width(280.0),
                    );
                    if !response.has_focus() {
                        response.request_focus();
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked()
                            || (response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            if let Some(action) = self.take_rename(&id) {
                                self.rename_session(&id, &action);
                            }
                            self.renaming = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.renaming = None;
                        }
                    });
                });
            if !open {
                self.renaming = None;
            }
        }

        // Plugin browser: a searchable window over catalogue + machine.
        if self.show_browser {
            let mut browser_action = None;
            let configured: Vec<String> = self.plugins.mcp.keys().cloned().collect();
            egui::Window::new("Add a plugin")
                .id(egui::Id::new("plugin-browser"))
                .default_width(440.0)
                .min_width(260.0)
                .max_width(640.0)
                .default_height(420.0)
                .resizable(true)
                .open(&mut self.show_browser)
                .show(ctx, |ui| {
                    if let Some(note) = &self.status {
                        ui.label(egui::RichText::new(note).color(theme::ok()).small());
                    }
                    if let Some(err) = &self.error {
                        ui.label(egui::RichText::new(err).color(theme::danger()).small());
                    }
                    egui::ScrollArea::vertical()
                        .max_height(440.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            browser_action = ui::plugin_browser::show(
                                ui,
                                &mut BrowserState {
                                    query: &mut self.catalog_query,
                                    category: &mut self.catalog_category,
                                    line: &mut self.browser_line,
                                    available: &self.available,
                                    configured: &configured,
                                    online: &self.online,
                                    directory: &self.directory,
                                },
                            );
                        });
                });
            if let Some(act) = browser_action {
                self.apply_browser_action(act, ctx);
                self.show_browser = true;
            }
        }

        // Model factory: the full Aura Code provider → model selector.
        if self.model_factory.open {
            let mut open = self.model_factory.open;
            let mut factory_action = None;
            let current_model = self.config.model_id.clone();
            egui::Window::new("Model factory")
                .id(egui::Id::new("model-factory"))
                .default_width(980.0)
                .default_height(740.0)
                .min_width(700.0)
                .max_width(1140.0)
                .resizable(true)
                .open(&mut open)
                .show(ctx, |ui| {
                    factory_action = ui::model_factory::show(
                        ui,
                        &mut self.model_factory,
                        &current_model,
                        &self.config.custom_providers,
                    );
                });
            self.model_factory.open = open;
            if let Some(action) = factory_action {
                self.apply_model_factory(action, ctx);
            }
        }

        // Subagent Kanban Board: graphical 4-lane popup over Crew + Chat subagents.
        if self.kanban.open {
            let catalog = self
                .model_factory
                .all_known_models(&self.config.custom_providers);
            let chat_title = self
                .session
                .as_ref()
                .map(|s| s.header.title.trim().to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "Current conversation".to_string());
            let chat_tools = self.cards.len();
            let chat_last_tool = self
                .cards
                .last()
                .map(|c| {
                    if c.summary.trim().is_empty() {
                        c.name.clone()
                    } else {
                        c.summary.clone()
                    }
                })
                .unwrap_or_default();
            let chat_live_preview = if !self.live.content.trim().is_empty() {
                self.live.content.clone()
            } else {
                self.live.reasoning.clone()
            };
            let kanban_action = ui::kanban::show_window(
                ctx,
                &mut self.kanban,
                &mut ui::kanban::KanbanContext {
                    swarm: &mut self.swarm,
                    crew_task: &mut self.crew_task,
                    config: &mut self.config,
                    catalog: &catalog,
                    chat_busy: self.busy,
                    chat_title: &chat_title,
                    chat_tools,
                    chat_last_tool: &chat_last_tool,
                    chat_live_preview: &chat_live_preview,
                    chat_steps: &self.live_steps,
                    chat_subagents: &self.chat_subagents,
                },
            );
            match kanban_action {
                Some(ui::kanban::KanbanAction::Crew(ui::members::SwarmAction::Run)) => {
                    self.run_swarm(ctx);
                }
                Some(ui::kanban::KanbanAction::Crew(ui::members::SwarmAction::Stop)) => {
                    self.swarm.reset();
                }
                Some(ui::kanban::KanbanAction::Crew(ui::members::SwarmAction::SaveConfig)) => {
                    if let Err(e) = self.config.save() {
                        self.error = Some(format!("could not save agent config: {e}"));
                    }
                }
                Some(ui::kanban::KanbanAction::Crew(ui::members::SwarmAction::SendToChat(
                    text,
                ))) => {
                    if !self.draft.trim().is_empty() {
                        self.draft.push_str("\n\n");
                    }
                    self.draft.push_str(&text);
                    self.view = View::Chat;
                    self.focus_composer = true;
                }
                Some(ui::kanban::KanbanAction::Crew(ui::members::SwarmAction::OpenKanban)) => {
                    self.kanban.open = true;
                }
                Some(ui::kanban::KanbanAction::ClearChatSubagents) => {
                    self.chat_subagents
                        .retain(|s| s.state == harness_core::agent::SubagentState::Running);
                }
                None => {}
            }
        }

        // Execution Targets & Permissions Studio floating window (Track 3)
        if self.targets_modal.open {
            let active_id = self.config.active_target.clone();
            let active_perm = self.config.effective_permission();
            let targets_snapshot = self.config.targets.clone();
            let wd = self.workspace_dir();
            if let Some(act) = ui::targets::show_window(
                ctx,
                &mut self.targets_modal,
                &active_id,
                active_perm,
                &targets_snapshot,
                &wd,
            ) {
                self.handle_targets_action(act);
            }
        }

        if self.busy || bg_running > 0 || self.swarm.busy() || !self.mcp_connecting.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.command_busy.is_some() {
            // The engine answers on a worker thread; keep the frame alive so
            // the spinner moves and the answer lands without a mouse move.
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        // Mirror any egui label/selection copy (Ctrl+C) cleanly to native Wayland/X11 clipboard
        ui::mirror_egui_copied_text(ctx);
    }
}

#[cfg(test)]
mod studio_shell_tests {
    use super::*;
    #[test]
    fn oversized_children_do_not_resize_side_panels() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 400.0))),
            ..Default::default()
        };
        for _ in 0..2 {
            let _ = ctx.run(input.clone(), |ctx| {
                let left = egui::SidePanel::left("resize-left").default_width(196.0).show(ctx, |ui| {
                    panel_contents(ui, |ui| ui.set_min_width(700.0));
                });
                let right = egui::SidePanel::right("resize-right").default_width(220.0).show(ctx, |ui| {
                    panel_contents(ui, |ui| ui.set_min_width(700.0));
                });
                assert!((left.response.rect.width() - 196.0).abs() <= 1.0);
                assert!((right.response.rect.width() - 220.0).abs() <= 1.0);
            });
        }
    }

    use harness_core::config::ThemeChoice;
    use harness_core::session::SessionHeader;

    #[test]
    fn studio_shell_renders_cleanly_at_desktop_and_narrow_viewports_across_themes() {
        let sessions = vec![SessionHeader {
            id: "s1".into(),
            title: "Aura Circle shell QA".into(),
            created: chrono::Utc::now(),
            blank_slate: true,
            profile_id: "default".into(),
            source: "harness".into(),
        }];
        let profiles = harness_core::config::default_profiles();
        let running_ids = std::collections::BTreeSet::from(["s1".to_string()]);
        let empty_set = std::collections::BTreeSet::new();
        for choice in [
            ThemeChoice::AuraCircle,
            ThemeChoice::Nature,
            ThemeChoice::AtelierPaper,
        ] {
            for (w, h) in [(1440.0_f32, 900.0_f32), (720.0_f32, 540.0_f32)] {
                let ctx = egui::Context::default();
                theme::apply(&ctx, choice);
                let mut query = String::new();
                let mut source_filter = ui::sidebar::SessionSourceFilter::All;
                let mut md_cache = egui_commonmark::CommonMarkCache::default();
                let mut images = ui::chat::ImageCache::new();
                let live = ui::chat::LiveTurn::default();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w, h),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    egui::SidePanel::left("activity-rail")
                        .resizable(false)
                        .exact_width(48.0)
                        .show(ctx, |ui| {
                            let _ = ui::rail::show(
                                ui,
                                &RailState {
                                    logo: None,
                                    working: true,
                                    sidebar_open: true,
                                    in_settings: false,
                                    in_memory: false,
                                    in_skills: false,
                                    in_cron: false,
                                    in_channels: false,
                                    in_images: false,
                                    workspace_mode: WorkspaceMode::Chat,
                                    right_panel: false,
                                    right_tab: RightTab::Files,
                                    kanban_open: false,
                                    active_agents: 2,
                                    pinned_skills_count: 1,
                                    active_crons_count: 2,
                                    configured_channels_count: 4,
                                    plugin_ok: true,
                                    theme: choice,
                                },
                            );
                        });
                    egui::TopBottomPanel::bottom("status-strip")
                        .exact_height(26.0)
                        .show(ctx, |ui| {
                            let _ = ui::statusbar::show(
                                ui,
                                &StatusBarState {
                                    waiting_approval: false,
                                    busy: true,
                                    parallel_running: 2,
                                    bg_running: 1,
                                    target_label: "Local",
                                    target_is_local: true,
                                    permission: harness_core::targets::PermissionPreset::FullAccess,
                                    targets_open: false,
                                    command_busy: None,
                                    has_error: false,
                                    tool_count: 42,
                                    plugin_status: "18 MCP · 42 tools",
                                    plugin_ok: true,
                                    chrome: ChromeChipState::Connected(12),
                                    chrome_tip: "Connected",
                                    kanban_open: false,
                                    active_agents: 2,
                                    terminal_open: false,
                                    terminal_tabs: 1,
                                },
                            );
                        });
                    egui::SidePanel::left("sidebar")
                        .default_width(240.0)
                        .show(ctx, |ui| {
                            let _ = ui::sidebar::show(
                                ui,
                                &mut SidebarState {
                                    sessions: &sessions,
                                    cli_sessions: &[],
                                    source_filter: &mut source_filter,
                                    current_id: Some("s1"),
                                    search_query: &mut query,
                                    running_ids: &running_ids,
                                    approval_ids: &empty_set,
                                    unread_ids: &empty_set,
                                },
                            );
                        });
                    egui::TopBottomPanel::top("workspace-topbar")
                        .exact_height(38.0)
                        .show(ctx, |ui| {
                            let _ = ui::topbar::show(
                                ui,
                                &TopBarState {
                                    in_chat_view: true,
                                    workspace_mode: WorkspaceMode::Chat,
                                    editor_tab_count: 0,
                                    root_name: "aura-harness",
                                    root_full: "/mnt/bigdata/aura-harness",
                                    title: "Aura Circle shell QA",
                                    right_panel: false,
                                    blank_slate: true,
                                    profiles: &profiles,
                                    active_profile_id: "default",
                                    waiting_approval: false,
                                    command_busy: None,
                                    has_error: false,
                                },
                            );
                        });
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = ui::chat::show(
                            ui,
                            &mut ChatState {
                                messages: &[],
                                live: &live,
                                steps: &[],
                                cards: &[],
                                busy: false,
                                cache: &mut md_cache,
                                images: &mut images,
                                notes: &[],
                                logo: None,
                            },
                        );
                    });
                });
                assert!(
                    !output.shapes.is_empty(),
                    "shell must paint visible shapes for {choice:?} at {w}x{h}"
                );
            }
        }
    }

    #[test]
    fn memory_and_skills_studios_render_cleanly_headless() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, ThemeChoice::AuraCircle);
        let mut mem = ui::memory::MemoryStudioState::default();
        mem.aura_md = "# Standing rules\nStay fast.".into();
        let mut sk = ui::skills::SkillsStudioState::default();
        sk.skills.push(harness_core::skills::SkillEntry {
            id: "release-check".into(),
            name: "release-check".into(),
            description: "Verify release build".into(),
            scope: harness_core::skills::SkillScope::Agents,
            path: std::path::PathBuf::from("/tmp/SKILL.md"),
            body: "# Steps\n1. Test".into(),
        });
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let out_mem = ctx.run(input.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = ui::memory::show(ui, &mut mem);
            });
        });
        assert!(!out_mem.shapes.is_empty());

        let out_sk = ctx.run(input.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = ui::skills::show(ui, &mut sk, &["release-check".into()], &[], true);
            });
        });
        assert!(!out_sk.shapes.is_empty());

        let targets = harness_core::targets::default_targets();
        let mut tstate = ui::targets::TargetsModalState::default();
        tstate.open_for("local-sandbox", &targets);
        let out_tgt = ctx.run(input.clone(), |ctx| {
            let _ = ui::targets::show_window(
                ctx,
                &mut tstate,
                "local-full",
                harness_core::targets::PermissionPreset::FullAccess,
                &targets,
                std::path::Path::new("/tmp"),
            );
        });
        assert!(!out_tgt.shapes.is_empty());

        let mut cron_st = ui::cron::CronStudioState::default();
        let job = harness_core::cron::AutomationJob::new_shell("j1", "Daily check", "echo hi");
        cron_st.jobs.push(job.clone());
        cron_st.selected_id = Some("j1".into());
        cron_st.draft = Some(job);
        let out_cron = ctx.run(input.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = ui::cron::show(ui, &mut cron_st, &["telegram".into(), "mattermost:agents".into()]);
            });
        });
        assert!(!out_cron.shapes.is_empty());

        let mut ch_st = ui::channels::ChannelsHubState::default();
        ch_st.channels.push(harness_core::channels::ChannelSummary {
            id: "mattermost".into(),
            kind: harness_core::channels::ChannelKind::Mattermost,
            name: "Mattermost".into(),
            configured: true,
            config_source: "~/.aura/mattermost.json".into(),
            detail: "http://127.0.0.1:8065 · 3 channels".into(),
            default_target: "agents".into(),
            targets: vec!["agents".into(), "town-square".into()],
        });
        ch_st.selected_id = Some("mattermost".into());
        let out_ch = ctx.run(input.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = ui::channels::show(ui, &mut ch_st, true);
            });
        });
        assert!(!out_ch.shapes.is_empty());

        let mut img_st = ui::images::ImageStudioState::default();
        img_st.prompt = "Minimal obsidian emblem".into();
        let out_img = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = ui::images::show(ui, &mut img_st);
            });
        });
        assert!(!out_img.shapes.is_empty());
    }
}
