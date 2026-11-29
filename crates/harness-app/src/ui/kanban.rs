//! Graphical Subagent Kanban Board popup window.
//!
//! Visualizes both multi-agent Crew orchestrations (`Lead` + parallel specialists)
//! and live `spawn_subagent` / `update_steps` activity from the main chat across
//! four Kanban lanes: **Queued / Standby**, **In Progress**, **Review & Scoring**,
//! and **Completed**. Clicking any card opens an inspector drawer showing the
//! agent's full assignment, model, live tool activity, score, and output.

use egui::{Align, Color32, Layout, RichText, Rounding, Stroke, Ui};
use harness_core::agent::{AgentStep, SubagentProgress, SubagentState};
use harness_core::config::Config;
use harness_core::models::ModelInfo;

use crate::theme;
use crate::ui::members::{MemberStatus, Phase, Swarm, SwarmAction};
use crate::ui::{clickable_pill, ghost_button, model_dropdown, pill_badge, primary_button, section_card, text_edit, TextEditSpec};

/// Which Kanban column a card sits in right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KanbanLane {
    Standby,
    Running,
    Review,
    Done,
}

impl KanbanLane {
    pub const ALL: [Self; 4] = [Self::Standby, Self::Running, Self::Review, Self::Done];

    pub fn title(self) -> &'static str {
        match self {
            Self::Standby => "QUEUED / STANDBY",
            Self::Running => "IN PROGRESS",
            Self::Review => "REVIEW & SCORING",
            Self::Done => "COMPLETED",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Standby => "Ready roles & pending tasks",
            Self::Running => "Actively streaming & calling tools",
            Self::Review => "Orchestrator judging & scoring",
            Self::Done => "Finished outputs & verdicts",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Standby => theme::dim(),
            Self::Running => theme::accent(),
            Self::Review => theme::info(),
            Self::Done => theme::ok(),
        }
    }
}

/// Visual origin badge for a card on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardOrigin {
    Lead,
    Crew,
    ChatMain,
    ChatSubagent,
}

impl CardOrigin {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Lead => "ORCHESTRATOR",
            Self::Crew => "CREW AGENT",
            Self::ChatMain => "MAIN AGENT",
            Self::ChatSubagent => "CHAT SUBAGENT",
        }
    }
}

/// One normalized agent card rendered in a Kanban lane.
#[derive(Debug, Clone)]
pub struct KanbanCard {
    pub id: String,
    pub lane: KanbanLane,
    pub origin: CardOrigin,
    pub name: String,
    pub model: String,
    pub status_label: String,
    pub is_error: bool,
    pub is_running: bool,
    /// What this agent is assigned to do (or role brief while on standby).
    pub task: String,
    pub tools: usize,
    pub last_tool: String,
    pub output: String,
    pub score: Option<i8>,
    pub score_reason: String,
    pub standing: Option<i64>,
}

/// Persistent UI state for the Kanban popup window.
#[derive(Debug, Default)]
pub struct KanbanState {
    pub open: bool,
    pub selected_card: Option<String>,
    pub filter: String,
    pub show_roster_models: bool,
}

/// Inputs borrowed from `App` to render one Kanban frame.
pub struct KanbanContext<'a> {
    pub swarm: &'a mut Swarm,
    pub crew_task: &'a mut String,
    pub config: &'a mut Config,
    pub catalog: &'a [ModelInfo],
    pub chat_busy: bool,
    pub chat_title: &'a str,
    pub chat_tools: usize,
    pub chat_last_tool: &'a str,
    pub chat_live_preview: &'a str,
    pub chat_steps: &'a [AgentStep],
    pub chat_subagents: &'a [SubagentProgress],
}

/// Actions emitted from the Kanban board back to `App`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KanbanAction {
    Crew(SwarmAction),
    ClearChatSubagents,
}

/// Build the full list of Kanban cards from live Crew + Chat state.
#[allow(clippy::too_many_arguments)]
pub fn build_board_cards(
    swarm: &Swarm,
    config: &Config,
    chat_busy: bool,
    chat_title: &str,
    chat_tools: usize,
    chat_last_tool: &str,
    chat_live_preview: &str,
    chat_steps: &[AgentStep],
    chat_subagents: &[SubagentProgress],
) -> Vec<KanbanCard> {
    let mut cards = Vec::new();

    let main_model_name = if config.model_id.trim().is_empty() {
        "DeepSeek V4.1 Flash 1017".to_string()
    } else {
        harness_core::models::display_name(&config.model_id)
    };
    let lead_default_name = if config.lead_model_id.trim().is_empty() {
        main_model_name.clone()
    } else {
        harness_core::models::display_name(&config.lead_model_id)
    };
    let sub_default_name = if config.subagent_default_model_id.trim().is_empty() {
        main_model_name.clone()
    } else {
        harness_core::models::display_name(&config.subagent_default_model_id)
    };

    // 1. Main Chat Agent card when active or when AGY plan steps exist.
    if chat_busy || !chat_steps.is_empty() {
        let step_summary = if chat_steps.is_empty() {
            String::new()
        } else {
            let done = chat_steps
                .iter()
                .filter(|s| s.status == "done" || s.status == "skipped")
                .count();
            let active = chat_steps
                .iter()
                .find(|s| s.status == "in_progress")
                .map(|s| format!(" · {}", s.title))
                .unwrap_or_default();
            format!("[Plan {done}/{}]{active}", chat_steps.len())
        };
        let task_desc = if !step_summary.is_empty() {
            format!("{chat_title}\n{step_summary}")
        } else {
            chat_title.to_string()
        };
        cards.push(KanbanCard {
            id: "chat-main".into(),
            lane: if chat_busy {
                KanbanLane::Running
            } else {
                KanbanLane::Done
            },
            origin: CardOrigin::ChatMain,
            name: "Primary Chat Agent".into(),
            model: main_model_name.clone(),
            status_label: if chat_busy {
                "WORKING".into()
            } else {
                "IDLE · PLAN DONE".into()
            },
            is_error: false,
            is_running: chat_busy,
            task: task_desc,
            tools: chat_tools,
            last_tool: chat_last_tool.to_string(),
            output: chat_live_preview.to_string(),
            score: None,
            score_reason: String::new(),
            standing: None,
        });
    }

    // 2. Delegated `spawn_subagent` workers from main chat.
    for sub in chat_subagents {
        let (lane, status_label, is_running, is_error) = match sub.state {
            SubagentState::Running => (KanbanLane::Running, "RUNNING".to_string(), true, false),
            SubagentState::Done => (KanbanLane::Done, "DONE".to_string(), false, false),
            SubagentState::Failed => (KanbanLane::Done, "FAILED".to_string(), false, true),
        };
        cards.push(KanbanCard {
            id: format!("chat-sub-{}", sub.call_id),
            lane,
            origin: CardOrigin::ChatSubagent,
            name: sub.role.clone(),
            model: harness_core::models::display_name(&sub.model),
            status_label,
            is_error,
            is_running,
            task: sub.task.clone(),
            tools: sub.tools,
            last_tool: sub.last_tool.clone(),
            output: sub.preview.clone(),
            score: None,
            score_reason: String::new(),
            standing: None,
        });
    }

    // 3. Crew Orchestrator & Specialist Subagents.
    if swarm.phase == Phase::Idle {
        // Show configured Lead + enabled specialists in Standby so the user can
        // immediately see who is on the roster, their role brief, and their model.
        cards.push(KanbanCard {
            id: "crew-lead".into(),
            lane: KanbanLane::Standby,
            origin: CardOrigin::Lead,
            name: "Lead Orchestrator".into(),
            model: lead_default_name,
            status_label: "STANDBY".into(),
            is_error: false,
            is_running: false,
            task: "Divides complex crew tasks into focused assignments, dispatches specialists in parallel, and scores every report.".into(),
            tools: 0,
            last_tool: String::new(),
            output: String::new(),
            score: None,
            score_reason: String::new(),
            standing: None,
        });

        for agent in config.agents.iter().filter(|a| a.enabled) {
            let model_name = if agent.model_id.trim().is_empty() {
                sub_default_name.clone()
            } else {
                harness_core::models::display_name(&agent.model_id)
            };
            let standing = swarm.standing.get(&agent.id).map(|s| s.total);
            cards.push(KanbanCard {
                id: format!("crew-{}", agent.id),
                lane: KanbanLane::Standby,
                origin: CardOrigin::Crew,
                name: agent.name.clone(),
                model: model_name,
                status_label: "STANDBY".into(),
                is_error: false,
                is_running: false,
                task: agent.brief.clone(),
                tools: 0,
                last_tool: String::new(),
                output: String::new(),
                score: None,
                score_reason: String::new(),
                standing,
            });
        }
    } else {
        for (idx, member) in swarm.members.iter().enumerate() {
            let is_lead = idx == 0;
            let model_name = if !member.model_label.trim().is_empty() {
                member.model_label.clone()
            } else if is_lead {
                lead_default_name.clone()
            } else {
                sub_default_name.clone()
            };
            let is_error = member.status == MemberStatus::Error;
            let is_running = member.status == MemberStatus::Running;

            let (lane, status_label, task_text) = if is_lead {
                match swarm.phase {
                    Phase::Planning => (
                        KanbanLane::Running,
                        "PLANNING".to_string(),
                        "Dividing overall task into per-specialist assignments…".to_string(),
                    ),
                    Phase::Dispatched => (
                        KanbanLane::Review,
                        "AWAITING REPORTS".to_string(),
                        "Waiting for parallel specialists to finish so scoring can begin.".to_string(),
                    ),
                    Phase::Reviewing => (
                        KanbanLane::Review,
                        "SCORING".to_string(),
                        "Reviewing specialist reports, assigning scores (-2..+2), and synthesizing verdict…".to_string(),
                    ),
                    Phase::Done => (
                        KanbanLane::Done,
                        "VERDICT READY".to_string(),
                        "Scored all specialists and produced final crew recommendation.".to_string(),
                    ),
                    Phase::Error => (
                        KanbanLane::Done,
                        "STOPPED".to_string(),
                        member
                            .error
                            .clone()
                            .unwrap_or_else(|| "Crew run stopped early.".into()),
                    ),
                    Phase::Idle => unreachable!(),
                }
            } else {
                let job = if !member.assignment.trim().is_empty() {
                    member.assignment.clone()
                } else {
                    member.brief.clone()
                };
                match (swarm.phase, member.status) {
                    (Phase::Planning, _) | (_, MemberStatus::Idle) => (
                        KanbanLane::Standby,
                        "QUEUED".to_string(),
                        "Waiting for Lead Orchestrator assignment…".to_string(),
                    ),
                    (_, MemberStatus::Running) => {
                        (KanbanLane::Running, "RUNNING".to_string(), job)
                    }
                    (Phase::Dispatched | Phase::Reviewing, MemberStatus::Done)
                        if member.score.is_none() =>
                    {
                        (KanbanLane::Review, "READY FOR REVIEW".to_string(), job)
                    }
                    (_, MemberStatus::Done) => (KanbanLane::Done, "FINISHED".to_string(), job),
                    (_, MemberStatus::Error) => (
                        KanbanLane::Done,
                        "ERROR".to_string(),
                        member.error.clone().unwrap_or(job),
                    ),
                }
            };

            let standing = swarm.standing.get(&member.id).map(|s| s.total);
            let output = if let Some(err) = &member.error {
                if member.answer.trim().is_empty() {
                    format!("Error: {err}")
                } else {
                    format!("{}\n\nError: {err}", member.answer)
                }
            } else {
                member.answer.clone()
            };

            cards.push(KanbanCard {
                id: format!("crew-live-{idx}-{}", member.id),
                lane,
                origin: if is_lead {
                    CardOrigin::Lead
                } else {
                    CardOrigin::Crew
                },
                name: member.name.clone(),
                model: model_name,
                status_label,
                is_error,
                is_running,
                task: task_text,
                tools: member.tools,
                last_tool: member.last_tool.clone(),
                output,
                score: member.score,
                score_reason: member.reason.clone(),
                standing,
            });
        }
    }

    cards
}

/// Count currently active agents across Crew and Chat for the top-bar badge.
pub fn active_agent_count(
    swarm: &Swarm,
    chat_busy: bool,
    chat_subagents: &[SubagentProgress],
) -> usize {
    let crew_running = swarm.members.iter().filter(|m| m.running()).count();
    let chat_sub_running = chat_subagents
        .iter()
        .filter(|s| s.state == SubagentState::Running)
        .count();
    crew_running + chat_sub_running + usize::from(chat_busy)
}

/// Render the floating Subagent Kanban Board window when `state.open` is true.
pub fn show_window(
    ctx: &egui::Context,
    state: &mut KanbanState,
    kctx: &mut KanbanContext<'_>,
) -> Option<KanbanAction> {
    if !state.open {
        return None;
    }

    let mut open = state.open;
    let mut action = None;

    egui::Window::new("Subagent Kanban Board")
        .id(egui::Id::new("subagent-kanban-window"))
        .default_size([1080.0, 680.0])
        .min_width(780.0)
        .min_height(480.0)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .show(ctx, |ui| {
            action = show_contents(ui, state, kctx);
        });

    state.open = open;
    action
}

fn show_contents(
    ui: &mut Ui,
    state: &mut KanbanState,
    kctx: &mut KanbanContext<'_>,
) -> Option<KanbanAction> {
    let mut action = None;

    let cards = build_board_cards(
        kctx.swarm,
        kctx.config,
        kctx.chat_busy,
        kctx.chat_title,
        kctx.chat_tools,
        kctx.chat_last_tool,
        kctx.chat_live_preview,
        kctx.chat_steps,
        kctx.chat_subagents,
    );

    let counts = [
        cards.iter().filter(|c| c.lane == KanbanLane::Standby).count(),
        cards.iter().filter(|c| c.lane == KanbanLane::Running).count(),
        cards.iter().filter(|c| c.lane == KanbanLane::Review).count(),
        cards.iter().filter(|c| c.lane == KanbanLane::Done).count(),
    ];

    // 1. Graphical pipeline flow strip across the top.
    paint_topology_strip(ui, counts, kctx.swarm.phase);
    ui.add_space(6.0);

    // 2. Crew dispatch & filter control bar.
    section_card(ui, |ui| {
        let crew_busy = kctx.swarm.busy();
        ui.horizontal(|ui| {
            let task_w = (ui.available_width() - 330.0).max(200.0);
            text_edit(
                ui,
                kctx.crew_task,
                TextEditSpec::singleline()
                    .width(task_w)
                    .hint("Dispatch a multi-agent task (Lead divides → Specialists run in parallel → Lead scores)…"),
            );

            if crew_busy {
                let stop_btn = egui::Button::new(
                    RichText::new("■ Stop Crew")
                        .color(Color32::WHITE)
                        .strong()
                        .size(12.0),
                )
                .fill(theme::danger())
                .rounding(Rounding::same(6.0));
                if ui.add(stop_btn).clicked() {
                    action = Some(KanbanAction::Crew(SwarmAction::Stop));
                }
            } else {
                let any_enabled = kctx.config.agents.iter().any(|a| a.enabled);
                let ready = !kctx.crew_task.trim().is_empty() && any_enabled;
                if primary_button(ui, "▶ Dispatch Crew", ready)
                    .on_hover_text(if ready {
                        "Run Lead Orchestrator + enabled Specialists in parallel"
                    } else {
                        "Enter a task on the left to dispatch the crew"
                    })
                    .clicked()
                    && ready
                {
                    action = Some(KanbanAction::Crew(SwarmAction::Run));
                }
            }

            if clickable_pill(
                ui,
                if state.show_roster_models {
                    "▾ Role Models"
                } else {
                    "▸ Role Models"
                },
                theme::text_secondary(),
                state.show_roster_models,
            )
            .on_hover_text("Configure which model powers Lead and each Specialist subagent")
            .clicked()
            {
                state.show_roster_models = !state.show_roster_models;
            }

            if !kctx.chat_subagents.is_empty()
                && ghost_button(ui, "Clear history")
                    .on_hover_text("Clear finished chat subagent cards")
                    .clicked()
            {
                action = Some(KanbanAction::ClearChatSubagents);
            }
        });

        if state.show_roster_models {
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            let main_name = if kctx.config.model_id.trim().is_empty() {
                "Main model".to_string()
            } else {
                harness_core::models::display_name(&kctx.config.model_id)
            };
            let follow_main = format!("Follow main ({main_name})");
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new("Lead:").color(theme::dim()).small());
                if model_dropdown(
                    ui,
                    "kanban-lead-model",
                    &mut kctx.config.lead_model_id,
                    &follow_main,
                    kctx.catalog,
                    190.0,
                ) {
                    changed = true;
                }
                ui.label(RichText::new("Subagent default:").color(theme::dim()).small());
                if model_dropdown(
                    ui,
                    "kanban-sub-default",
                    &mut kctx.config.subagent_default_model_id,
                    &follow_main,
                    kctx.catalog,
                    190.0,
                ) {
                    changed = true;
                }
                if !state.filter.is_empty() || cards.len() > 3 {
                    ui.label(RichText::new("Filter:").color(theme::dim()).small());
                    text_edit(
                        ui,
                        &mut state.filter,
                        TextEditSpec::singleline()
                            .hint("role, model, task…")
                            .width(150.0),
                    );
                }
            });
            let sub_def_label = if kctx.config.subagent_default_model_id.trim().is_empty() {
                format!("Default ({main_name})")
            } else {
                format!(
                    "Default ({})",
                    harness_core::models::display_name(&kctx.config.subagent_default_model_id)
                )
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (idx, agent) in kctx.config.agents.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut agent.enabled, "").changed() {
                            changed = true;
                        }
                        ui.label(RichText::new(&agent.name).small().strong());
                        if model_dropdown(
                            ui,
                            ("kanban-agent-model", idx, agent.id.as_str()),
                            &mut agent.model_id,
                            &sub_def_label,
                            kctx.catalog,
                            165.0,
                        ) {
                            changed = true;
                        }
                    });
                }
            });
            if changed {
                action = Some(KanbanAction::Crew(SwarmAction::SaveConfig));
            }
        }
    });

    ui.add_space(8.0);

    // Filter cards if search text is entered.
    let q = state.filter.trim().to_lowercase();
    let visible_cards: Vec<&KanbanCard> = cards
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.name.to_lowercase().contains(&q)
                || c.model.to_lowercase().contains(&q)
                || c.task.to_lowercase().contains(&q)
                || c.last_tool.to_lowercase().contains(&q)
        })
        .collect();

    let selected_detail = state
        .selected_card
        .as_deref()
        .and_then(|id| cards.iter().find(|c| c.id == id));

    let board_height = if selected_detail.is_some() {
        (ui.available_height() - 185.0).max(210.0)
    } else {
        (ui.available_height() - 8.0).max(260.0)
    };

    // 3. Four-Lane Graphical Kanban Columns.
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), board_height),
        Layout::top_down(Align::Min),
        |ui| {
            ui.columns(4, |cols| {
                for (col_idx, lane) in KanbanLane::ALL.into_iter().enumerate() {
                    let col = &mut cols[col_idx];
                    let lane_cards: Vec<&&KanbanCard> = visible_cards
                        .iter()
                        .filter(|c| c.lane == lane)
                        .collect();

                    egui::Frame::none()
                        .fill(theme::field())
                        .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                        .rounding(Rounding::same(9.0))
                        .inner_margin(egui::Margin::same(8.0))
                        .show(col, |ui| {
                            ui.set_min_height((board_height - 20.0).max(180.0));
                            // Colored top accent bar per lane.
                            let bar_w = ui.available_width();
                            let (bar_rect, _) = ui.allocate_exact_size(
                                egui::vec2(bar_w, 3.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                bar_rect,
                                Rounding::same(1.5),
                                if lane_cards.is_empty() {
                                    theme::border_subtle()
                                } else {
                                    lane.color()
                                },
                            );
                            ui.add_space(3.0);

                            ui.horizontal(|ui| {
                                if lane == KanbanLane::Running && !lane_cards.is_empty() {
                                    ui.add(
                                        egui::Spinner::new()
                                            .size(11.0)
                                            .color(theme::accent()),
                                    );
                                }
                                ui.label(
                                    RichText::new(lane.title())
                                        .color(if lane_cards.is_empty() {
                                            theme::dim()
                                        } else {
                                            theme::text()
                                        })
                                        .strong()
                                        .size(11.2),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    pill_badge(
                                        ui,
                                        &format!("{}", lane_cards.len()),
                                        lane.color(),
                                    );
                                });
                            });
                            ui.label(
                                RichText::new(lane.subtitle())
                                    .color(theme::faint())
                                    .size(10.5),
                            );
                            ui.add_space(6.0);

                            egui::ScrollArea::vertical()
                                .id_salt(("kanban-lane-scroll", col_idx))
                                .max_height((board_height - 74.0).max(120.0))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if lane_cards.is_empty() {
                                        ui.add_space(18.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("No agents in lane")
                                                    .color(theme::faint())
                                                    .italics()
                                                    .size(11.2),
                                            );
                                        });
                                    }
                                    for card in lane_cards {
                                        let is_selected = state.selected_card.as_deref()
                                            == Some(card.id.as_str());
                                        if render_kanban_card(ui, card, is_selected) {
                                            if is_selected {
                                                state.selected_card = None;
                                            } else {
                                                state.selected_card = Some(card.id.clone());
                                            }
                                        }
                                        ui.add_space(6.0);
                                    }
                                });
                        });
                }
            });
        },
    );

    // 4. Bottom Inspector Drawer when a card is clicked.
    if let Some(card) = selected_detail {
        ui.add_space(6.0);
        let mut close_drawer = false;
        section_card(ui, |ui| {
            ui.horizontal(|ui| {
                pill_badge(ui, card.origin.tag(), card.lane.color());
                ui.label(
                    RichText::new(&card.name)
                        .color(theme::text())
                        .strong()
                        .size(13.5),
                );
                pill_badge(ui, &format!("◆ {}", card.model), theme::accent());
                if let Some(score) = card.score {
                    let s_col = if score < 0 {
                        theme::danger()
                    } else {
                        theme::ok()
                    };
                    pill_badge(ui, &format!("Score {score:+}"), s_col);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ghost_button(ui, "✕ Close").clicked() {
                        close_drawer = true;
                    }
                    if !card.output.trim().is_empty() {
                        if ghost_button(ui, "Send to chat")
                            .on_hover_text("Insert this agent's findings into the chat composer")
                            .clicked()
                        {
                            action = Some(KanbanAction::Crew(SwarmAction::SendToChat(format!(
                                "### {} ({})\n{}",
                                card.name,
                                card.model,
                                card.output.trim()
                            ))));
                        }
                        if ghost_button(ui, "Copy output").clicked() {
                            ui.ctx().copy_text(card.output.clone());
                        }
                    }
                });
            });
            ui.label(
                RichText::new(format!("Task / Role: {}", card.task))
                    .color(theme::dim())
                    .size(11.5),
            );
            if !card.score_reason.is_empty() {
                ui.label(
                    RichText::new(format!("Orchestrator note: {}", card.score_reason))
                        .color(theme::text_secondary())
                        .size(11.5),
                );
            }
            ui.add_space(3.0);
            egui::Frame::none()
                .fill(theme::field())
                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("kanban-detail-output")
                        .max_height(88.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let body = if !card.output.trim().is_empty() {
                                card.output.trim()
                            } else if card.is_running {
                                "Agent is running — streaming output and tool calls will appear here…"
                            } else {
                                "Standby — dispatch a crew task above or trigger spawn_subagent in chat."
                            };
                            ui.label(
                                RichText::new(body)
                                    .color(if card.output.trim().is_empty() {
                                        theme::dim()
                                    } else {
                                        theme::text()
                                    })
                                    .size(12.0),
                            );
                        });
                });
        });
        if close_drawer {
            state.selected_card = None;
        }
    }

    action
}

/// Paint the horizontal 4-stage visual delegation diagram across the top of the window.
fn paint_topology_strip(ui: &mut Ui, counts: [usize; 4], phase: Phase) {
    let width = ui.available_width();
    let height = 46.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }

    let stages = [
        ("01  ROSTER / QUEUE", counts[0], KanbanLane::Standby),
        ("02  PARALLEL RUN", counts[1], KanbanLane::Running),
        ("03  LEAD REVIEW", counts[2], KanbanLane::Review),
        ("04  VERDICT / DONE", counts[3], KanbanLane::Done),
    ];

    let gap = 22.0;
    let node_w = ((width - gap * 3.0) / 4.0).max(120.0);
    let painter = ui.painter();

    for (i, (label, count, lane)) in stages.iter().enumerate() {
        let min_x = rect.left() + i as f32 * (node_w + gap);
        let node_rect = egui::Rect::from_min_size(
            egui::pos2(min_x, rect.top() + 2.0),
            egui::vec2(node_w, height - 4.0),
        );

        let is_hot = (*lane == KanbanLane::Running && *count > 0)
            || (*lane == KanbanLane::Review
                && matches!(phase, Phase::Dispatched | Phase::Reviewing))
            || (*lane == KanbanLane::Done && phase == Phase::Done && *count > 0);

        let fill = if is_hot {
            theme::badge_fill(lane.color())
        } else {
            theme::card()
        };
        let stroke_col = if is_hot {
            lane.color()
        } else {
            theme::border_subtle()
        };

        painter.rect_filled(node_rect, Rounding::same(8.0), fill);
        painter.rect_stroke(
            node_rect,
            Rounding::same(8.0),
            Stroke::new(if is_hot { 1.4_f32 } else { 1.0_f32 }, stroke_col),
        );

        painter.circle_filled(
            egui::pos2(node_rect.left() + 12.0, node_rect.center().y),
            4.0,
            if *count > 0 {
                lane.color()
            } else {
                theme::faint()
            },
        );

        painter.text(
            egui::pos2(node_rect.left() + 22.0, node_rect.center().y),
            egui::Align2::LEFT_CENTER,
            *label,
            egui::FontId::proportional(11.5),
            if is_hot {
                theme::text()
            } else {
                theme::text_secondary()
            },
        );

        painter.text(
            egui::pos2(node_rect.right() - 10.0, node_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{count}"),
            egui::FontId::monospace(12.0),
            if *count > 0 {
                lane.color()
            } else {
                theme::faint()
            },
        );

        // Connector wire + arrowhead to the next stage.
        if i < 3 {
            let start = egui::pos2(node_rect.right() + 2.0, node_rect.center().y);
            let end = egui::pos2(node_rect.right() + gap - 3.0, node_rect.center().y);
            let wire_col = if is_hot {
                lane.color()
            } else {
                theme::border_strong()
            };
            painter.line_segment([start, end], Stroke::new(1.5_f32, wire_col));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(end.x, end.y),
                    egui::pos2(end.x - 5.0, end.y - 3.5),
                    egui::pos2(end.x - 5.0, end.y + 3.5),
                ],
                wire_col,
                Stroke::NONE,
            ));
        }
    }
}

/// Render one interactive agent card inside a Kanban column. Returns true on click.
fn render_kanban_card(ui: &mut Ui, card: &KanbanCard, selected: bool) -> bool {
    let accent_color = if card.is_error {
        theme::danger()
    } else {
        card.lane.color()
    };

    let stroke = if selected {
        Stroke::new(1.5_f32, theme::accent())
    } else if card.is_running {
        Stroke::new(1.0_f32, theme::badge_stroke(theme::accent()))
    } else {
        Stroke::new(1.0_f32, theme::border_subtle())
    };

    let inner = egui::Frame::none()
        .fill(if selected {
            theme::bubble()
        } else {
            theme::card()
        })
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin {
            left: 11.0,
            right: 9.0,
            top: 8.0,
            bottom: 8.0,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            // Row 1: Origin tag + status pill / score.
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(card.origin.tag())
                        .color(theme::faint())
                        .monospace()
                        .strong()
                        .size(9.5),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(score) = card.score {
                        let s_col = if score < 0 {
                            theme::danger()
                        } else {
                            theme::ok()
                        };
                        pill_badge(ui, &format!("{score:+}"), s_col);
                    }
                    pill_badge(ui, &card.status_label, accent_color);
                });
            });

            // Row 2: Agent name.
            ui.label(
                RichText::new(&card.name)
                    .color(theme::text())
                    .strong()
                    .size(13.2),
            );

            // Row 3: Model badge.
            ui.label(
                RichText::new(format!("◆ {}", short_line(&card.model, 34)))
                    .color(theme::accent())
                    .monospace()
                    .size(10.8),
            );

            ui.add_space(3.0);

            // Row 4: What this agent is doing.
            ui.label(
                RichText::new(short_multiline(&card.task, 120))
                    .color(theme::text_secondary())
                    .size(11.6),
            );

            // Row 5: Live tool call strip if present.
            if !card.last_tool.trim().is_empty() {
                ui.add_space(4.0);
                egui::Frame::none()
                    .fill(theme::field())
                    .rounding(Rounding::same(4.0))
                    .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("⚙ {}", short_line(&card.last_tool, 46)))
                                    .color(theme::dim())
                                    .monospace()
                                    .size(10.5),
                            )
                            .truncate(),
                        );
                    });
            }

            // Row 6: Output preview when completed or streaming.
            if !card.output.trim().is_empty() {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!("↳ {}", short_line(&card.output, 64)))
                        .color(if card.is_error {
                            theme::danger()
                        } else {
                            theme::dim()
                        })
                        .italics()
                        .size(10.8),
                );
            }

            // Row 7: Footer telemetry (tool count + standing + inspect cue).
            if card.tools > 0 || card.standing.is_some() {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    if card.tools > 0 {
                        ui.label(
                            RichText::new(format!("{} tool{}", card.tools, if card.tools == 1 { "" } else { "s" }))
                                .color(theme::faint())
                                .monospace()
                                .size(10.2),
                        );
                    }
                    if let Some(st) = card.standing {
                        if st != 0 {
                            ui.label(
                                RichText::new(format!("standing {st:+}"))
                                    .color(if st > 0 { theme::ok() } else { theme::warn() })
                                    .monospace()
                                    .size(10.2),
                            );
                        }
                    }
                });
            }
        });

    let rect = inner.response.rect;
    // Left vertical status stripe inside the card.
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.top() + 7.0),
            egui::pos2(rect.left() + 4.0, rect.bottom() - 7.0),
        ),
        Rounding::same(1.5),
        accent_color,
    );

    let click_id = ui.make_persistent_id(("kanban-card-click", card.id.as_str()));
    let resp = ui
        .interact(rect, click_id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Click to inspect full assignment & agent output");
    if resp.hovered() && !selected {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(8.0),
            Stroke::new(1.0_f32, theme::accent().gamma_multiply(0.6)),
        );
    }
    resp.clicked()
}

fn short_line(s: &str, max_chars: usize) -> String {
    let first = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if first.chars().count() <= max_chars {
        return first.to_string();
    }
    let cut: String = first.chars().take(max_chars).collect();
    format!("{cut}…")
}

fn short_multiline(s: &str, max_chars: usize) -> String {
    let clean = s.trim();
    if clean.chars().count() <= max_chars {
        return clean.to_string();
    }
    let cut: String = clean.chars().take(max_chars).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::members::CrewEvent;

    #[test]
    fn idle_board_lists_lead_and_enabled_specialists_in_standby() {
        let swarm = Swarm::new();
        let config = Config::default();
        let cards = build_board_cards(
            &swarm,
            &config,
            false,
            "New chat",
            0,
            "",
            "",
            &[],
            &[],
        );
        assert_eq!(cards.len(), 4); // Lead + 3 default analysts
        assert!(cards.iter().all(|c| c.lane == KanbanLane::Standby));
        assert_eq!(cards[0].origin, CardOrigin::Lead);
    }

    #[test]
    fn live_crew_and_chat_subagents_move_across_kanban_lanes() {
        let mut swarm = Swarm::new();
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        swarm.start(rx);

        tx.try_send(CrewEvent::Phase(Phase::Dispatched)).unwrap();
        tx.try_send(CrewEvent::Assign(1, "Audit crates/harness-core".into()))
            .unwrap();
        tx.try_send(CrewEvent::Assign(2, "Check failure modes".into()))
            .unwrap();
        tx.try_send(CrewEvent::Member(
            1,
            harness_core::agent::LoopEvent::Finished { rounds: 1 },
        ))
        .unwrap();
        swarm.drain();

        let chat_subs = vec![SubagentProgress {
            call_id: "sub1".into(),
            role: "Code Researcher".into(),
            model: "openrouter/free".into(),
            task: "Inspect MCP schema normalization".into(),
            state: SubagentState::Running,
            tools: 2,
            last_tool: "read_file(api.rs)".into(),
            preview: "Reading normalize_parameters…".into(),
        }];

        let config = Config::default();
        let cards = build_board_cards(
            &swarm,
            &config,
            true,
            "Fix Moonshot 400",
            3,
            "$ cargo test",
            "Running tests…",
            &[],
            &chat_subs,
        );

        // Main chat + running chat_sub + Risk Analyst = Running
        let running: Vec<&KanbanCard> =
            cards.iter().filter(|c| c.lane == KanbanLane::Running).collect();
        assert!(running.iter().any(|c| c.origin == CardOrigin::ChatMain));
        assert!(running.iter().any(|c| c.name == "Code Researcher"));
        assert!(running.iter().any(|c| c.id.contains("risk-analyst")));

        // Lead (awaiting reports) + finished Research Analyst (unscored) = Review
        let review: Vec<&KanbanCard> =
            cards.iter().filter(|c| c.lane == KanbanLane::Review).collect();
        assert!(review.iter().any(|c| c.origin == CardOrigin::Lead));
        assert!(review.iter().any(|c| c.id.contains("research-analyst")));

        // Critic Analyst never assigned yet = Standby
        let standby: Vec<&KanbanCard> =
            cards.iter().filter(|c| c.lane == KanbanLane::Standby).collect();
        assert!(standby.iter().any(|c| c.id.contains("critic-analyst")));

        assert_eq!(active_agent_count(&swarm, true, &chat_subs), 3);
    }
}
