//! Top-level egui layout — the `eframe::App::update` render pass,
//! moved out of `main.rs` to keep both under the size ceiling.

use std::time::Duration;

use eframe::egui;

use harness_core::agent::Approval;
use harness_core::api::Message;

use crate::theme;
use crate::ui;
use crate::ui::chat::{ChatAction, ChatState};
use crate::ui::editor::{EditorAction, WorkspaceMode};
use crate::ui::filetree::FileTreeAction;
use crate::ui::input::{ComposerAction, ComposerState};
use crate::ui::plugin_browser::BrowserState;
use crate::ui::settings::SettingsState;
use crate::ui::sidebar::SidebarState;
use crate::ui::terminal::TerminalAction;
use crate::ui::RightTab;
use crate::{load_img_texture, App, View};

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_app(ctx, None);
    }
}

impl App {
    pub(crate) fn render_app(&mut self, ctx: &egui::Context, mut host_ui: Option<&mut egui::Ui>) {
        macro_rules! show_panel {
            ($panel:expr, |$ui:ident| $body:block) => {
                if let Some(ref mut parent) = host_ui {
                    $panel.show_inside(parent, |$ui| $body);
                } else {
                    $panel.show(ctx, |$ui| $body);
                }
            };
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
                View::Chat => View::Settings,
                View::Settings => View::Chat,
            };
        }
        if !term_focused {
            // Ctrl+E cycles Chat -> Split -> Code -> Chat.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::E)) {
                self.view = View::Chat;
                self.workspace_mode = match self.workspace_mode {
                    WorkspaceMode::Chat => WorkspaceMode::Split,
                    WorkspaceMode::Split => WorkspaceMode::Code,
                    WorkspaceMode::Code => WorkspaceMode::Chat,
                };
                if self.workspace_mode.has_editor() {
                    self.editor.focus_active();
                }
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
            // Ctrl+N starts a fresh conversation and puts focus in the composer.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::N)) {
                self.new_session();
                self.view = View::Chat;
                self.focus_composer = true;
            }
            // Ctrl+P opens the command palette, the same shortcut as the TUI.
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::P)) {
                self.palette.open = !self.palette.open;
                self.palette.selected = 0;
                self.focus_composer = true;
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
            || self.bg_saved_auto_approve != self.config.auto_approve
        {
            self.bg_saved_image = self.config.background_image.trim().to_string();
            self.bg_saved_opacity = self.config.background_opacity;
            self.bg_saved_auto_approve = self.config.auto_approve;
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

        let mut sidebar_action = None;
        let sidebar_frame = egui::Frame::side_top_panel(&ctx.style())
            .fill(if bg_on {
                ctx.style().visuals.panel_fill
            } else {
                theme::panel()
            })
            .inner_margin(egui::Margin::symmetric(10.0, 8.0));
        show_panel!(egui::SidePanel::left("sidebar")
            .frame(sidebar_frame)
            .resizable(true)
            .default_width(244.0)
            .width_range(196.0..=340.0),
            |ui| {
                sidebar_action = ui::sidebar::show(
                    ui,
                    &SidebarState {
                        sessions: &self.sessions,
                        current_id: current_id.as_deref(),
                        plugin_status: &plugin_line,
                        plugin_ok: self.mcp_failures.is_empty(),
                        mark: self.logo.as_ref(),
                        theme: self.config.theme,
                    },
                );
            });
        if let Some(action) = sidebar_action {
            self.handle_sidebar(action);
            if self.config.theme != self.applied_theme {
                self.applied_theme = self.config.theme;
                theme::apply(ctx, self.applied_theme);
                ctx.request_repaint();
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
            let mut right_import_aura = false;
            let mut right_disable_failing = false;
            let mut right_remove_server: Option<String> = None;
            let mut file_action: Option<FileTreeAction> = None;
            let configured: Vec<String> = self.plugins.mcp.keys().cloned().collect();
            let mut tab = self.right_tab;
            let project_root = self.file_tree.root.clone();
            let right_frame = egui::Frame::side_top_panel(&ctx.style())
                .fill(if bg_on {
                    ctx.style().visuals.panel_fill
                } else {
                    theme::panel()
                })
                .inner_margin(egui::Margin::symmetric(10.0, 8.0));
            show_panel!(egui::SidePanel::right("right-panel")
                .frame(right_frame)
                .resizable(true)
                .default_width(340.0)
                .width_range(180.0..=620.0),
                |ui| {
                    ui.set_min_width(0.0);
                    ui.set_max_width(ui.available_width());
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
                                                    theme::accent()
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
                                                        ui.horizontal(|ui| {
                                                            if ui.checkbox(&mut srv.enabled, "").changed() {
                                                                toggled = true;
                                                            }
                                                            let (dot_r, _) = ui.allocate_exact_size(
                                                                egui::vec2(7.0, 7.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            ui.painter().circle_filled(
                                                                dot_r.center(),
                                                                3.0,
                                                                status_color,
                                                            );
                                                            let lbl = ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(name)
                                                                        .color(if srv.enabled {
                                                                            theme::text()
                                                                        } else {
                                                                            theme::dim()
                                                                        })
                                                                        .monospace()
                                                                        .size(12.0),
                                                                )
                                                                .truncate(),
                                                            );
                                                            if let Some(e) = err {
                                                                lbl.on_hover_text(e);
                                                            }
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(egui::Align::Center),
                                                                |ui| {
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
                                                                },
                                                            );
                                                        });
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
                });
            self.right_tab = tab;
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

        // Workspace header bar: active chat title + project badge on the left,
        // live turn telemetry + Chrome bridge + Inspector toggle on the right.
        let top_frame = egui::Frame::side_top_panel(&ctx.style())
            .fill(if bg_on {
                ctx.style().visuals.panel_fill
            } else {
                theme::panel()
            })
            .inner_margin(egui::Margin::symmetric(14.0, 6.0));
        show_panel!(egui::TopBottomPanel::top("panel-toggle-bar")
            .frame(top_frame),
            |ui| {
                // Allocate right-hand status pills FIRST so a long conversation
                // title on the left truncates cleanly instead of colliding with them.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let panel_label = if self.right_panel {
                        "≡ Inspector"
                    } else {
                        "≡ Open panel"
                    };
                    if ui::clickable_pill(
                        ui,
                        panel_label,
                        theme::text_secondary(),
                        self.right_panel,
                    )
                    .on_hover_text(
                        "Show or hide the Files / Preview / Plugins / Agents inspector · Ctrl+B",
                    )
                    .clicked()
                    {
                        self.right_panel = !self.right_panel;
                    }

                    let term_label = if self.terminal.sessions.len() > 1 {
                        format!(">_ Term ({})", self.terminal.sessions.len())
                    } else {
                        ">_ Term".to_string()
                    };
                    let term_color = if self.terminal.open {
                        theme::accent()
                    } else {
                        theme::text_secondary()
                    };
                    if ui::clickable_pill(ui, &term_label, term_color, self.terminal.open)
                        .on_hover_text(
                            "Toggle built-in interactive PTY terminal drawer · Ctrl+J or Ctrl+`",
                        )
                        .clicked()
                    {
                        let cwd = self.workspace_dir();
                        self.terminal.toggle_drawer(&cwd);
                        if self.terminal.open && self.view == View::Settings {
                            self.view = View::Chat;
                        }
                    }

                    let active_agents = ui::kanban::active_agent_count(
                        &self.swarm,
                        self.busy,
                        &self.chat_subagents,
                    );
                    let (board_label, board_color) = if active_agents > 0 {
                        (format!("● {active_agents} active · Board"), theme::accent())
                    } else {
                        ("◆ Agent Board".to_string(), theme::text_secondary())
                    };
                    if ui::clickable_pill(ui, &board_label, board_color, self.kanban.open)
                        .on_hover_text(
                            "Open the graphical Subagent Kanban Board popup window · Ctrl+K",
                        )
                        .clicked()
                    {
                        self.kanban.open = !self.kanban.open;
                    }

                    let chrome_cfg = self.plugins.mcp.get("aura_chrome");
                    let chrome_tools =
                        self.mcp_tool_counts.get("aura_chrome").copied().unwrap_or(0);
                    let chrome_connecting = self.mcp_connecting.contains("aura_chrome");
                    let chrome_err = self.mcp_errors.get("aura_chrome");
                    let (chrome_text, chrome_color, chrome_tip) =
                        match (chrome_cfg, chrome_connecting, chrome_err) {
                            (Some(cfg), true, _) if cfg.enabled => (
                                "● Chrome…".to_string(),
                                theme::warn(),
                                "Connecting aura_chrome MCP bridge (ws://127.0.0.1:7341)"
                                    .to_string(),
                            ),
                            (Some(cfg), false, Some(err)) if cfg.enabled => (
                                "! Retry Chrome".to_string(),
                                theme::danger(),
                                format!("aura_chrome error: {err}\nClick to reconnect"),
                            ),
                            (Some(cfg), false, None) if cfg.enabled && chrome_tools > 0 => (
                                format!("● Chrome · {chrome_tools}t"),
                                theme::ok(),
                                "Aura for Chrome MCP bridge connected — click to open Plugins"
                                    .to_string(),
                            ),
                            _ => (
                                "○ Chrome".to_string(),
                                theme::dim(),
                                "Click to enable Aura for Chrome MCP control".to_string(),
                            ),
                        };
                    if ui::clickable_pill(ui, &chrome_text, chrome_color, false)
                        .on_hover_text(chrome_tip)
                        .clicked()
                    {
                        if self
                            .plugins
                            .mcp
                            .get("aura_chrome")
                            .is_some_and(|c| {
                                c.enabled && !self.mcp_errors.contains_key("aura_chrome")
                            })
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

                    let waiting = self.cards.iter().any(|c| c.awaiting_approval());
                    if waiting {
                        ui::pill_badge(ui, "! Waiting for approval", theme::warn());
                    } else if let Some(command) = &self.command_busy {
                        ui::pill_badge(ui, &format!("Running {command}…"), theme::warn());
                        ui.add(egui::Spinner::new().size(11.0).color(theme::warn()));
                    } else if self.busy {
                        ui::pill_badge(ui, "Working…", theme::warn());
                        ui.add(egui::Spinner::new().size(11.0).color(theme::warn()));
                    } else if self.error.is_some() {
                        ui::pill_badge(ui, "! Error", theme::danger());
                    } else {
                        ui::pill_badge(ui, "● Ready", theme::ok());
                    }

                    let remain = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(remain, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if self.view == View::Chat {
                                let tab_count = self.editor.buffers.len();
                                let code_lbl = if tab_count > 0 {
                                    format!("Code ({tab_count})")
                                } else {
                                    "Code".to_string()
                                };
                                let prev_mode = self.workspace_mode;
                                ui::segmented_tabs(
                                    ui,
                                    &mut self.workspace_mode,
                                    &[
                                        (WorkspaceMode::Chat, "Chat"),
                                        (WorkspaceMode::Split, "Split"),
                                        (WorkspaceMode::Code, code_lbl.as_str()),
                                    ],
                                );
                                if self.workspace_mode != prev_mode
                                    && self.workspace_mode.has_editor()
                                {
                                    self.editor.focus_active();
                                }
                            }
                            let root_name = self
                                .file_tree
                                .root
                                .canonicalize()
                                .ok()
                                .and_then(|p| {
                                    p.file_name().map(|n| n.to_string_lossy().to_string())
                                })
                                .unwrap_or_else(|| self.file_tree.root.display().to_string());
                            if !root_name.is_empty()
                                && remain > 210.0
                                && ui::clickable_pill(
                                    ui,
                                    &format!("/{root_name}"),
                                    theme::dim(),
                                    false,
                                )
                                .on_hover_text(format!(
                                    "Workspace: {}\nClick to open Files inspector",
                                    self.file_tree.root.display()
                                ))
                                .clicked()
                            {
                                self.right_panel = true;
                                self.right_tab = RightTab::Files;
                            }
                            let title = if self.view == View::Settings {
                                "Settings"
                            } else {
                                self.session
                                    .as_ref()
                                    .map(|s| s.header.title.trim())
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or("New chat")
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(title)
                                        .color(theme::text())
                                        .strong()
                                        .size(13.2),
                                )
                                .truncate(),
                            );
                        },
                    );
                });
            });

        let mut settings_action = None;
        let mut chat_action = None;
        let mut editor_action = EditorAction::None;
        let mut term_action = TerminalAction::None;
        let workspace_dir = self.workspace_dir();
        let tight_ide = self.view == View::Chat
            && (self.workspace_mode.has_editor() || self.terminal.open);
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
                                            },
                                        );
                                    });
                            }
                        }
                    }
                }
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
                .min_width(380.0)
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

        if self.busy || self.swarm.busy() || !self.mcp_connecting.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.command_busy.is_some() {
            // The engine answers on a worker thread; keep the frame alive so
            // the spinner moves and the answer lands without a mouse move.
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}
