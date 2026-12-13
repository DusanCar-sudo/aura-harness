//! Calm 38px Workspace Header: mode switch, workspace chip, truncated title,
//! Profile selector, Blank Slate isolation toggle, and right-inspector toggle.

use crate::theme;
use crate::ui;
use crate::ui::editor::WorkspaceMode;
use egui::{Align, Layout, RichText, Ui};
use harness_core::config::WorkspaceProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopBarAction {
    SetWorkspaceMode(WorkspaceMode),
    OpenFiles,
    ToggleInspector,
    ToggleBlankSlate,
    SelectProfile(String),
}

pub struct TopBarState<'a> {
    pub in_chat_view: bool,
    pub workspace_mode: WorkspaceMode,
    pub editor_tab_count: usize,
    pub root_name: &'a str,
    pub root_full: &'a str,
    pub title: &'a str,
    pub right_panel: bool,
    pub blank_slate: bool,
    pub profiles: &'a [WorkspaceProfile],
    pub active_profile_id: &'a str,
    pub waiting_approval: bool,
    pub command_busy: Option<&'a str>,
    pub has_error: bool,
}

pub fn show(ui: &mut Ui, state: &TopBarState<'_>) -> Option<TopBarAction> {
    let mut action = None;

    // Right side allocated first so long session titles truncate cleanly instead of colliding.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        let panel_label = if state.right_panel {
            "≡ Inspector"
        } else {
            "≡ Panel"
        };
        if ui::clickable_pill(ui, panel_label, theme::text_secondary(), state.right_panel)
            .on_hover_text("Toggle Files / Preview / Plugins / Agents inspector · Ctrl+B")
            .clicked()
        {
            action = Some(TopBarAction::ToggleInspector);
        }

        if state.in_chat_view {
            let violet = theme::quad_colors()[3];
            let blank_lbl = if state.blank_slate {
                "◇ Blank Slate"
            } else {
                "◇ Blank"
            };
            if ui::clickable_pill(
                ui,
                blank_lbl,
                if state.blank_slate {
                    violet
                } else {
                    theme::dim()
                },
                state.blank_slate,
            )
            .on_hover_text(if state.blank_slate {
                "Blank Slate ACTIVE — AURA.md, memory, and skills are stripped for this session.\nClick to return to normal context."
            } else {
                "Toggle Blank Slate clean-room mode (isolates this session from AURA.md, memory, and skills)"
            })
            .clicked()
            {
                action = Some(TopBarAction::ToggleBlankSlate);
            }

            if !state.profiles.is_empty() && ui.available_width() > 360.0 {
                let active_name = state
                    .profiles
                    .iter()
                    .find(|p| p.id == state.active_profile_id)
                    .map(|p| p.name.as_str())
                    .unwrap_or("Default");
                let mut chosen = state.active_profile_id.to_string();
                egui::ComboBox::from_id_salt("topbar-profile")
                    .width(96.0)
                    .selected_text(
                        RichText::new(active_name)
                            .color(theme::text_secondary())
                            .size(11.5),
                    )
                    .show_ui(ui, |ui| {
                        for p in state.profiles {
                            ui.selectable_value(&mut chosen, p.id.clone(), &p.name)
                                .on_hover_text(&p.description);
                        }
                    });
                if chosen != state.active_profile_id {
                    action = Some(TopBarAction::SelectProfile(chosen));
                }
            }
        }

        // Only surface an attention pill in the top header when user action or error demands it.
        if state.waiting_approval {
            ui::pill_badge(ui, "! Approval", theme::warn());
        } else if let Some(cmd) = state.command_busy {
            ui::pill_badge(ui, &format!("Running {cmd}…"), theme::warn());
            ui.add(egui::Spinner::new().size(11.0).color(theme::warn()));
        } else if state.has_error {
            ui::pill_badge(ui, "! Error", theme::danger());
        }

        let remain = ui.available_width().max(40.0);
        ui.allocate_ui_with_layout(
            egui::vec2(remain, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if state.in_chat_view {
                    let code_lbl = if state.editor_tab_count > 0 {
                        format!("Code ({})", state.editor_tab_count)
                    } else {
                        "Code".to_string()
                    };
                    let mut mode = state.workspace_mode;
                    ui::segmented_tabs(
                        ui,
                        &mut mode,
                        &[
                            (WorkspaceMode::Chat, "Chat"),
                            (WorkspaceMode::Split, "Split"),
                            (WorkspaceMode::Code, code_lbl.as_str()),
                            (WorkspaceMode::Plan, "Plan"),
                        ],
                    );
                    if mode != state.workspace_mode {
                        action = Some(TopBarAction::SetWorkspaceMode(mode));
                    }
                }

                if !state.root_name.is_empty()
                    && remain > 280.0
                    && ui::clickable_pill(
                        ui,
                        &format!("/{}", state.root_name),
                        theme::dim(),
                        false,
                    )
                    .on_hover_text(format!(
                        "Workspace: {}\nClick to open Files inspector",
                        state.root_full
                    ))
                    .clicked()
                {
                    action = Some(TopBarAction::OpenFiles);
                }

                ui.add(
                    egui::Label::new(
                        RichText::new(state.title)
                            .color(theme::text())
                            .strong()
                            .size(13.0),
                    )
                    .truncate(),
                );
            },
        );
    });

    action
}
