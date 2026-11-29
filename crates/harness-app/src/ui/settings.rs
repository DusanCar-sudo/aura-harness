//! Settings sheet: API key, model defaults, system prompt, plugin inventory.
//!
//! The panel only edits state and reports an action; `main.rs` owns the disk
//! writes (credentials 0600, config.toml, plugins.toml).

use crate::theme;
use egui::{RichText, Ui};
use harness_core::config::{Config, EffortChoice, Plugins, ThemeChoice};
use harness_core::models;

/// An MCP server found on this machine that is not yet configured here.
#[derive(Debug, Clone)]
pub struct AvailableServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

impl AvailableServer {
    /// One-line description for the picker row.
    pub fn summary(&self) -> String {
        self.launch_line()
    }

    /// The launch line handed back to the app when this server is added.
    pub fn launch_line(&self) -> String {
        std::iter::once(&self.command)
            .chain(self.args.iter())
            .map(|token| {
                if token.contains(' ') {
                    format!("\"{token}\"")
                } else {
                    token.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What the user asked settings to do this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    SaveKey(String),
    SaveConfig,
    SavePlugins,
    Reconnect,
    /// Open the full provider → model factory.
    OpenModelFactory,
    /// Open Model Factory filtered to Free tiers & 4-account key pools (starting on Kilo Code).
    OpenFreeProviders,
    /// Open Model Factory straight to "+ Add custom provider".
    OpenAddProvider,
    /// Switch to the Agents crew panel.
    OpenAgents,
    /// Open the searchable plugin browser.
    OpenBrowser,
    ImportAuraMcp,
    DisableFailing,
    RemoveServer(String),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsTab {
    #[default]
    Model,
    Appearance,
    Agent,
    Plugins,
    About,
}

impl SettingsTab {
    const ALL: [SettingsTab; 5] = [
        Self::Model,
        Self::Agent,
        Self::Plugins,
        Self::Appearance,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Model => "Model & Providers",
            Self::Appearance => "Appearance & Voice",
            Self::Agent => "Agent Setup",
            Self::Plugins => "Plugins & MCP",
            Self::About => "Help & About",
        }
    }
}

pub struct SettingsState<'a> {
    pub config: &'a mut Config,
    pub plugins: &'a mut Plugins,
    pub key_input: &'a mut String,
    pub key_present: bool,
    /// One line per configured MCP server: "name — connected|disabled|failed".
    pub mcp_status: &'a [String],
    pub mcp_errors: &'a std::collections::BTreeMap<String, String>,
    /// One line per configured command tool: "name — command".
    pub cmd_tools: &'a [String],
    pub tool_count: usize,
    pub catalog: &'a [models::ModelInfo],
}

pub fn show(ui: &mut Ui, state: &mut SettingsState<'_>) -> Option<SettingsAction> {
    let mut action = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width();
            let col_w = avail.min(820.0);
            let side = ((avail - col_w) * 0.5).max(0.0);
            ui.horizontal(|ui| {
                if side > 0.5 {
                    ui.add_space(side);
                }
                ui.allocate_ui_with_layout(
                    egui::vec2(col_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Workspace Settings")
                                            .color(theme::text())
                                            .strong()
                                            .size(20.0),
                                    );
                                    crate::ui::pill_badge(
                                        ui,
                                        concat!("v", env!("CARGO_PKG_VERSION")),
                                        theme::accent(),
                                    );
                                });
                                let active_name = models::display_name(&state.config.model_id);
                                ui.label(
                                    RichText::new(format!(
                                        "Active model: {active_name} ({}) · Providers, agent loop, MCP plugins, and builders.",
                                        state.config.model_id,
                                    ))
                                    .color(theme::dim())
                                    .size(12.0),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::ui::ghost_button(ui, "✕  Back to chat")
                                        .on_hover_text("Return to chat (Ctrl+,)")
                                        .clicked()
                                    {
                                        action = Some(SettingsAction::Close);
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        theme::stripes_height(ui, 160.0, 2.5);
                        ui.add_space(10.0);

                        // Ensure the universal selector always has a model id.
                        if state.config.model_id.trim().is_empty() {
                            state.config.model_id = "deepseek-flash".to_string();
                        }
                        let family = models::provider_for_model(&state.config.model_id);
                        let provider_name =
                            models::provider(family).map(|p| p.name).unwrap_or(family);
                        if state.config.base_url.is_none() {
                            state.config.base_url =
                                harness_core::provider::base_url_for(&state.config.model_id);
                        }

                        let tab_id = egui::Id::new("settings-tab");
                        let mut tab: SettingsTab =
                            ui.memory(|m| m.data.get_temp(tab_id)).unwrap_or_default();
                        let tab_items = SettingsTab::ALL.map(|t| (t, t.label()));
                        crate::ui::segmented_tabs(ui, &mut tab, &tab_items);
                        ui.memory_mut(|m| m.data.insert_temp(tab_id, tab));
                        ui.add_space(10.0);

            if tab == SettingsTab::Model {
                let configured_names: Vec<&str> = models::PROVIDERS
                    .iter()
                    .filter(|p| !p.local && models::is_configured(p))
                    .map(|p| p.name)
                    .collect();
                ui.label(RichText::new("Providers & plans").color(theme::text()).strong());
                ui.small(
                    RichText::new(if configured_names.is_empty() {
                        "No remote API keys detected yet. Use Model Factory to configure any provider, Coding Plan, PAYG API Plan, or Custom gateway in ~/.aura/keys.json.".to_string()
                    } else {
                        format!(
                            "Ready ({}): {}",
                            configured_names.len(),
                            configured_names.join(", ")
                        )
                    })
                    .color(if configured_names.is_empty() { theme::warn() } else { theme::ok() }),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Configure providers & Coding / PAYG plans…").clicked() {
                        action = Some(SettingsAction::OpenModelFactory);
                    }
                    if ui
                        .button("Kilo Code & 4-Account Free Pools…")
                        .on_hover_text("Add up to 4+ account keys per provider with automatic daily-limit failover")
                        .clicked()
                    {
                        action = Some(SettingsAction::OpenFreeProviders);
                    }
                    if ui.button("+ Add custom OpenAI-compatible provider…").clicked() {
                        action = Some(SettingsAction::OpenAddProvider);
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Legacy DeepSeek fallback (stored in ~/.config/aura-harness/credentials, 0600):",
                    )
                    .color(theme::dim())
                    .small(),
                );
                ui.horizontal(|ui| {
                    crate::ui::text_edit(
                        ui,
                        state.key_input,
                        crate::ui::TextEditSpec::singleline()
                            .password(true)
                            .hint(if state.key_present {
                                "fallback stored — paste new DeepSeek key to replace"
                            } else {
                                "sk-… (optional DeepSeek fallback)"
                            })
                            .width(340.0),
                    );
                    if ui.button("Save fallback").clicked() {
                        action = Some(SettingsAction::SaveKey(state.key_input.clone()));
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.label(RichText::new("Active model").color(theme::text()).strong());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(models::display_name(&state.config.model_id))
                            .color(theme::accent())
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!("{} · {}", provider_name, state.config.model_id))
                            .color(theme::dim())
                            .small(),
                    );
                    if ui.button("Choose model…").clicked() {
                        action = Some(SettingsAction::OpenModelFactory);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Effort");
                    egui::ComboBox::from_id_salt("cfg-effort")
                        .selected_text(effort_label(state.config.reasoning_effort))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut state.config.reasoning_effort,
                                EffortChoice::None,
                                "thinking off",
                            );
                            ui.selectable_value(
                                &mut state.config.reasoning_effort,
                                EffortChoice::Low,
                                "low",
                            );
                            ui.selectable_value(
                                &mut state.config.reasoning_effort,
                                EffortChoice::High,
                                "high",
                            );
                            ui.selectable_value(
                                &mut state.config.reasoning_effort,
                                EffortChoice::Max,
                                "max",
                            );
                        });
                });

                // Show the auto-filled base URL for the selected model.
                let base = state
                    .config
                    .base_url
                    .clone()
                    .or_else(|| harness_core::provider::base_url_for(&state.config.model_id))
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label("Base URL");
                    ui.label(RichText::new(base).color(theme::dim()).small());
                });
            }
            if tab == SettingsTab::Appearance {
                ui.horizontal(|ui| {
                    ui.label("Theme");
                    egui::ComboBox::from_id_salt("cfg-theme")
                        .selected_text(state.config.theme.label())
                        .show_ui(ui, |ui| {
                            // Nine palettes; hover one for what it promises.
                            for choice in ThemeChoice::all() {
                                ui.selectable_value(&mut state.config.theme, choice, choice.label())
                                    .on_hover_text(choice.hint());
                            }
                        });
                    ui.small(if state.config.theme.is_dark() {
                        "dark"
                    } else {
                        "light"
                    })
                    .on_hover_text("whether the palette is drawn for a dark or light surface");
                    // A live swatch of the theme's own colours.
                    let p = crate::theme::palette_for(state.config.theme);
                    for color in [p.bg, p.panel, p.accent, p.stripes[1], p.text] {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(rect, egui::Rounding::same(3.0), color);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Background image");
                    crate::ui::text_edit(
                        ui,
                        &mut state.config.background_image,
                        crate::ui::TextEditSpec::singleline()
                            .width(220.0)
                            .hint("path to png/jpg/webp"),
                    );
                    if ui.button("Pick...").clicked() {
                        // A portal hiccup must not take the harness down.
                        let picked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            rfd::FileDialog::new()
                                .add_filter("image", &["png", "jpg", "jpeg", "webp", "bmp"])
                                .pick_file()
                        }))
                        .unwrap_or(None);
                        if let Some(path) = picked {
                            state.config.background_image = path.display().to_string();
                            // Save at once: a background that needs a restart to
                            // appear reads as broken.
                            let _ = state.config.save();
                        }
                    }
                    if ui.button("Clear").clicked() {
                        state.config.background_image.clear();
                        let _ = state.config.save();
                    }
                });
                let bg_set = !state.config.background_image.trim().is_empty();
                ui.add_enabled(
                    bg_set,
                    egui::Slider::new(&mut state.config.background_opacity, 0.0..=1.0)
                        .text("background strength"),
                );
                if bg_set {
                    ui.small(format!("active: {}", state.config.background_image));
                    if ui.link("clear it").clicked() {
                        state.config.background_image.clear();
                        let _ = state.config.save();
                    }
                } else {
                    ui.small("No background set. Pick a png/jpg/webp; it is drawn behind every panel.");
                }
                ui.add_space(10.0);
                ui.separator();
                ui.label(RichText::new("Voice").color(theme::text()).strong());
                let stt = harness_core::voice::stt_providers();
                let tts = harness_core::voice::tts_providers();
                ui.label(
                    RichText::new(format!(
                        "Speech to text: {}",
                        if stt.is_empty() { "no provider key found".to_string() } else { stt.join(" → ") }
                    ))
                    .color(if stt.is_empty() { theme::warn() } else { theme::ok() })
                    .small(),
                );
                ui.label(
                    RichText::new(format!(
                        "Text to speech: {}",
                        if tts.is_empty() { "no provider key found".to_string() } else { tts.join(" → ") }
                    ))
                    .color(if tts.is_empty() { theme::warn() } else { theme::ok() })
                    .small(),
                );
                if !harness_core::voice::recorder_available() {
                    ui.label(RichText::new("No microphone recorder found — install pw-record or arecord.").color(theme::warn()).small());
                }
                if !harness_core::voice::player_available() {
                    ui.label(RichText::new("No audio player found — install ffplay, paplay or pw-play.").color(theme::warn()).small());
                }
                ui.horizontal(|ui| {
                    ui.label("TTS voice");
                    crate::ui::text_edit(
                        ui,
                        &mut state.config.tts_voice,
                        crate::ui::TextEditSpec::singleline()
                            .hint("mimo_default, Mia, or an ElevenLabs id")
                            .width(260.0),
                    );
                });
                ui.small("Mic and speaker buttons live in the composer and on every assistant message.");
                ui.add_space(10.0);
            }
            if tab == SettingsTab::Agent {
                ui.label(RichText::new("Workspace & Loop Mode").color(theme::text()).strong());
                ui.horizontal(|ui| {
                    ui.label("Project root");
                    crate::ui::text_edit(
                        ui,
                        &mut state.config.project_root,
                        crate::ui::TextEditSpec::singleline()
                            .hint("path to project folder (empty = current dir)")
                            .width(280.0),
                    );
                    if ui.button("Pick folder…").clicked() {
                        let picked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            rfd::FileDialog::new().pick_folder()
                        }))
                        .unwrap_or(None);
                        if let Some(dir) = picked {
                            state.config.project_root = dir.display().to_string();
                            let _ = state.config.save();
                        }
                    }
                });
                ui.add_space(4.0);
                let active_preset = if state.config.agent_preset.trim().is_empty() {
                    "agy".to_string()
                } else {
                    state.config.agent_preset.trim().to_string()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label("Loop mode");
                    for (id, label, tip) in [
                        ("agy", "AGY Autonomous", "Structured plan (update_steps), parallel read/subagent waves, and verification"),
                        ("tight", "Tight & Direct", "Concise factual responses and exact file/line outputs"),
                        ("research", "Research & Audit", "Thorough parallel investigation with citations before acting"),
                        ("custom", "Custom only", "Only your own system prompt below"),
                    ] {
                        let selected = active_preset == id;
                        if ui
                            .selectable_label(selected, label)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            state.config.agent_preset = id.to_string();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.separator();

                ui.label(RichText::new("Orchestrator & Subagent Models").color(theme::text()).strong());
                ui.small(
                    RichText::new(
                        "Pick models from the dropdowns for the Lead orchestrator and spawned subagents. Custom per-subagent overrides live in the Agents panel.",
                    )
                    .color(theme::dim()),
                );
                let main_label = if state.config.model_id.trim().is_empty() {
                    "Main model".to_string()
                } else {
                    models::display_name(&state.config.model_id)
                };
                let follow = format!("Follow main ({main_label})");
                ui.horizontal(|ui| {
                    ui.label("Lead model");
                    crate::ui::model_dropdown(
                        ui,
                        "settings-lead-model",
                        &mut state.config.lead_model_id,
                        &follow,
                        state.catalog,
                        280.0,
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Subagent default");
                    crate::ui::model_dropdown(
                        ui,
                        "settings-subagent-model",
                        &mut state.config.subagent_default_model_id,
                        &follow,
                        state.catalog,
                        260.0,
                    );
                    if ui.button("Configure subagents…").clicked() {
                        action = Some(SettingsAction::OpenAgents);
                    }
                });
                ui.add_space(8.0);
                ui.separator();

                ui.label(RichText::new("Permissions & Instructions").color(theme::text()).strong());
                ui.checkbox(
                    &mut state.config.auto_approve,
                    "Auto-approve tool calls (full access)",
                );
                ui.small(
                    "On: shell, write_file, edit_file and command tools run without asking. Off: mutating tools ask before running.",
                );
                ui.add_space(4.0);
                ui.label("Custom system prompt");
                crate::ui::text_edit(
                    ui,
                    &mut state.config.system_prompt,
                    crate::ui::TextEditSpec::multiline()
                        .hint("Optional instructions appended to every conversation")
                        .rows(4)
                        .width(f32::INFINITY),
                );
                ui.checkbox(
                    &mut state.config.agentmem_mirror,
                    "Mirror session summaries to the shared AGENTMEM store",
                );
                ui.add_space(6.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!(
                        "Built-in & active tools ({} total)",
                        state.tool_count
                    ))
                    .color(theme::dim()),
                )
                .default_open(false)
                .show(ui, |ui| {
                    for tool in harness_core::builtins::BuiltinTool::all() {
                        let def = tool.def();
                        let policy = if tool.needs_approval() { "approval" } else { "auto" };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(def.name.as_str()).monospace().strong().small());
                            ui.small(def.description);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.small(policy);
                            });
                        });
                    }
                });
            }
            if tab == SettingsTab::Plugins {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Plugins").color(theme::text()).strong());
                    ui.label(
                        RichText::new(format!("{} tools loaded", state.tool_count))
                            .color(theme::dim())
                            .small(),
                    );
                });

                ui.label(RichText::new("MCP servers").color(theme::dim()).small());
                if state.mcp_status.is_empty() {
                    ui.label(RichText::new("none configured").color(theme::dim()).italics());
                }
                for line in state.mcp_status {
                    let color = if line.contains("failed") {
                        theme::danger()
                    } else if line.contains("disabled") {
                        theme::dim()
                    } else {
                        theme::ok()
                    };
                    ui.label(RichText::new(line).color(color).monospace().small());
                }

                ui.add_space(4.0);
                ui.label(RichText::new("Command tools").color(theme::dim()).small());
                if state.cmd_tools.is_empty() {
                    ui.label(RichText::new("none configured").color(theme::dim()).italics());
                }
                for line in state.cmd_tools {
                    ui.label(RichText::new(line).color(theme::text()).monospace().small());
                }

                // ---- get plugins ------------------------------------------------
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Get & manage plugins").color(theme::text()).strong());
                    if ui
                        .button("Search & Add Plugins…")
                        .on_hover_text("Open the unified plugin search, catalog, online MCP registry, and JSON import")
                        .clicked()
                    {
                        action = Some(SettingsAction::OpenBrowser);
                    }
                    if ui
                        .button("Import ~/.aura/mcp.json")
                        .on_hover_text("Import MCP servers declared in Aura Code's ~/.aura/mcp.json")
                        .clicked()
                    {
                        action = Some(SettingsAction::ImportAuraMcp);
                    }
                    if !state.mcp_errors.is_empty()
                        && ui
                            .button("Disable failing")
                            .on_hover_text("Disable servers that failed to boot so startup stays clean & fast")
                            .clicked()
                    {
                        action = Some(SettingsAction::DisableFailing);
                    }
                });

                // ---- configured -------------------------------------------------
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Configured plugins").color(theme::text()).strong());
                if state.plugins.mcp.is_empty() && state.plugins.cmd.is_empty() {
                    ui.label(RichText::new("none yet").color(theme::dim()).italics());
                }

                let mut remove: Option<String> = None;
                for (name, server) in state.plugins.mcp.iter_mut() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut server.enabled, "");
                        ui.label(RichText::new(name).color(theme::text()).monospace().small());
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} {}", server.command, server.args.join(" ")))
                                    .color(theme::dim())
                                    .small(),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Remove").clicked() {
                                remove = Some(name.clone());
                            }
                        });
                    });
                    if let Some(err) = state.mcp_errors.get(name) {
                        ui.label(
                            RichText::new(format!("   error: {err}"))
                                .color(theme::danger())
                                .small(),
                        );
                    }
                }
                for (name, tool) in state.plugins.cmd.iter_mut() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut tool.enabled, "");
                        ui.label(RichText::new(name).color(theme::text()).monospace().small());
                        ui.label(RichText::new(&tool.command).color(theme::dim()).small());
                    });
                }
                if let Some(name) = remove {
                    action = Some(SettingsAction::RemoveServer(name));
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Save")
                        .on_hover_text("Write these plugins to ~/.config/aura-harness/plugins.toml")
                        .clicked()
                    {
                        action = Some(SettingsAction::SavePlugins);
                    }
                    if ui
                        .button("Reconnect")
                        .on_hover_text("Restart MCP servers and reload tools")
                        .clicked()
                    {
                        action = Some(SettingsAction::Reconnect);
                    }
                });
            }
            if tab == SettingsTab::About {
                let model_name = models::display_name(&state.config.model_id);
                let effort_str = effort_label(state.config.reasoning_effort);
                let about_card = |ui: &mut Ui, title: &str, body: &mut dyn FnMut(&mut Ui)| {
                    egui::Frame::none()
                        .fill(theme::card())
                        .stroke(egui::Stroke::new(1.0, theme::border_subtle()))
                        .rounding(egui::Rounding::same(8.0))
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(title).color(theme::text()).strong().size(14.0));
                            ui.add_space(6.0);
                            body(ui);
                        });
                    ui.add_space(10.0);
                };

                about_card(ui, "Version & Active Model", &mut |ui| {
                    ui.label(
                        RichText::new(format!("Aura Harness: v{}", env!("CARGO_PKG_VERSION")))
                            .color(theme::ok())
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!("Active Model: {model_name}  [{}]", state.config.model_id))
                            .color(theme::text()),
                    );
                    ui.label(
                        RichText::new(format!("Provider: {provider_name}  ·  Effort: {effort_str}  ·  Tools: {}", state.tool_count))
                            .color(theme::dim()),
                    );
                });

                about_card(ui, "Help & Shortcuts", &mut |ui| {
                    for (key, desc) in [
                        ("Enter / Shift+Enter", "Send prompt / Insert newline"),
                        ("Ctrl+B", "Toggle right Inspector (Files, Preview, Plugins, Agents)"),
                        ("Ctrl+K", "Open Command Palette"),
                        ("Ctrl+,", "Open / close Workspace Settings"),
                        ("Right-click", "Cut / Copy / Paste / Select all in inputs; Copy message in chat"),
                        ("MCP Patchbay", "auto = standby until work demands it; always = boot at startup"),
                    ] {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(key).color(theme::accent()).monospace().size(12.0));
                            ui.label(RichText::new(format!("— {desc}")).color(theme::text_secondary()).size(12.0));
                        });
                    }
                });

                about_card(ui, "Builders — LeanPro IQ & Aura", &mut |ui| {
                    ui.label(
                        RichText::new("Built by Dušan Milosavljević · LeanPro IQ · Aura")
                            .color(theme::text())
                            .strong(),
                    );
                    ui.label(
                        RichText::new("Rugged local-first AI engineering suite: full-access agent harness, CLI, Chrome computer-use bridge, APIS terminal workspace, and Observer supervision.")
                            .color(theme::text_secondary())
                            .size(12.0),
                    );
                    ui.add_space(6.0);
                    for (comp, ver) in [
                        ("Aura Harness", concat!("v", env!("CARGO_PKG_VERSION"))),
                        ("Aura Code", "v0.22.0"),
                        ("Aura Chrome", "v1.1.0"),
                        ("AURA APIS", "v0.3.0"),
                        ("Observer", "v0.2.0"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{comp:<16}")).color(theme::dim()).monospace().size(12.0));
                            ui.label(RichText::new(ver).color(theme::ok()).monospace().size(12.0));
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to("GitHub (DusanCar-sudo)", "https://github.com/DusanCar-sudo");
                        ui.label(RichText::new("·").color(theme::dim()));
                        ui.hyperlink_to("Observer Site", "https://dusancar-sudo.github.io/observer-site/");
                    });
                });
            }
            if matches!(tab, SettingsTab::Model | SettingsTab::Agent | SettingsTab::Appearance) {
                ui.add_space(12.0);
                if crate::ui::primary_button(ui, "Save defaults", true).clicked() {
                    action = Some(SettingsAction::SaveConfig);
                }
            }
            ui.add_space(16.0);
                    },
                );
            });
        });

    action
}

fn effort_label(e: EffortChoice) -> &'static str {
    match e {
        EffortChoice::None => "thinking off",
        EffortChoice::Low => "low",
        EffortChoice::High => "high",
        EffortChoice::Max => "max",
    }
}

/// One-line MCP status used by both settings and the sidebar footer.
#[allow(dead_code)]
pub fn mcp_line(name: &str, enabled: bool, connected: bool) -> String {
    let state = if !enabled {
        "disabled"
    } else if connected {
        "connected"
    } else {
        "failed"
    };
    format!("{name} — {state}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_lines_report_state() {
        assert_eq!(mcp_line("mnemai", true, true), "mnemai — connected");
        assert_eq!(mcp_line("mnemai", true, false), "mnemai — failed");
        assert_eq!(mcp_line("mnemai", false, false), "mnemai — disabled");
    }

    #[test]
    fn labels_are_stable() {
        assert_eq!(effort_label(EffortChoice::Max), "max");
        assert_eq!(effort_label(EffortChoice::None), "thinking off");
    }
}
