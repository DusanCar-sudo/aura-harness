//! Bottom Status Strip (26px): operational telemetry, execution target badge,
//! MCP/tool health, Chrome bridge toggle, Agent Board, and PTY Terminal drawer.

use crate::theme;
use egui::{Align, Color32, Layout, RichText, Rounding, Sense, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarAction {
    OpenPlugins,
    ToggleTargets,
    ToggleChrome,
    ToggleKanban,
    ToggleTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeChipState {
    Disconnected,
    Connecting,
    Connected(usize),
    Error,
}

pub struct StatusBarState<'a> {
    pub waiting_approval: bool,
    pub busy: bool,
    pub parallel_running: usize,
    pub bg_running: usize,
    pub target_label: &'a str,
    pub target_is_local: bool,
    pub permission: harness_core::targets::PermissionPreset,
    pub targets_open: bool,
    pub command_busy: Option<&'a str>,
    pub has_error: bool,
    pub tool_count: usize,
    pub plugin_status: &'a str,
    pub plugin_ok: bool,
    pub chrome: ChromeChipState,
    pub chrome_tip: &'a str,
    pub kanban_open: bool,
    pub active_agents: usize,
    pub terminal_open: bool,
    pub terminal_tabs: usize,
}

pub fn show(ui: &mut Ui, state: &StatusBarState<'_>) -> Option<StatusBarAction> {
    let mut action = None;
    let total_w = ui.available_width();
    let compact = total_w < 620.0;
    let ultra_compact = total_w < 380.0;

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        // ── Right operational toggles ─────────────────────────────────────────
        let term_label = if ultra_compact {
            ">_".to_string()
        } else if state.terminal_tabs > 1 {
            format!(">_ Term ({})", state.terminal_tabs)
        } else {
            ">_ Term".to_string()
        };
        let term_fg = if state.terminal_open {
            theme::accent()
        } else {
            theme::text_secondary()
        };
        if status_button(ui, &term_label, term_fg, state.terminal_open)
            .on_hover_text("Toggle built-in interactive PTY terminal drawer · Ctrl+J or Ctrl+`")
            .clicked()
        {
            action = Some(StatusBarAction::ToggleTerminal);
        }

        let (board_label, board_fg) = if ultra_compact {
            ("◆".to_string(), if state.active_agents > 0 { theme::accent() } else { theme::text_secondary() })
        } else if state.active_agents > 0 {
            (format!("● {} · Board", state.active_agents), theme::accent())
        } else if compact {
            ("◆ Board".to_string(), theme::text_secondary())
        } else {
            ("◆ Agent Board".to_string(), theme::text_secondary())
        };
        if status_button(ui, &board_label, board_fg, state.kanban_open)
            .on_hover_text("Open graphical Subagent Kanban Board · Ctrl+K")
            .clicked()
        {
            action = Some(StatusBarAction::ToggleKanban);
        }

        let (chrome_text, chrome_fg) = match state.chrome {
            ChromeChipState::Connecting => ("● Chrome…".to_string(), theme::warn()),
            ChromeChipState::Error => ("! Retry Chrome".to_string(), theme::danger()),
            ChromeChipState::Connected(n) if compact => {
                let _ = n;
                ("● Chrome".to_string(), theme::ok())
            }
            ChromeChipState::Connected(n) => (format!("● Chrome · {n}t"), theme::ok()),
            ChromeChipState::Disconnected => ("○ Chrome".to_string(), theme::dim()),
        };
        if !ultra_compact
            && status_button(ui, &chrome_text, chrome_fg, false)
                .on_hover_text(state.chrome_tip)
                .clicked()
        {
            action = Some(StatusBarAction::ToggleChrome);
        }

        // ── Left telemetry & target strip ─────────────────────────────────────
        let remain = ui.available_width().max(40.0);
        ui.allocate_ui_with_layout(
            Vec2::new(remain, 20.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 7.0;

                // Turn status
                let (dot_col, status_txt) = if state.waiting_approval {
                    (theme::warn(), "Approval")
                } else if state.command_busy.is_some() {
                    (theme::warn(), "Running…")
                } else if state.busy {
                    (theme::warn(), "Working…")
                } else if state.has_error {
                    (theme::danger(), "Error")
                } else {
                    (theme::ok(), "Ready")
                };
                if state.busy || state.command_busy.is_some() {
                    ui.add(egui::Spinner::new().size(10.0).color(dot_col));
                } else {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0, dot_col);
                }
                ui.label(
                    RichText::new(status_txt)
                        .color(dot_col)
                        .strong()
                        .size(11.0),
                );

                if state.parallel_running > 1 || state.bg_running > 0 {
                    sep_dot(ui);
                    let par_lbl = if state.parallel_running > 1 {
                        format!("{} parallel", state.parallel_running)
                    } else {
                        format!("{} bg running", state.bg_running)
                    };
                    ui.label(
                        RichText::new(par_lbl)
                            .color(theme::quad_colors()[0])
                            .strong()
                            .size(11.0),
                    )
                    .on_hover_text("Parallel chat sessions executing concurrently in the background");
                }

                // Execution Target & Permission Switcher pill (Track 3)
                if !compact {
                    sep_dot(ui);
                    let perm_suffix = match state.permission {
                        harness_core::targets::PermissionPreset::FullAccess => "",
                        harness_core::targets::PermissionPreset::ConfirmMutating => " · Confirm",
                        harness_core::targets::PermissionPreset::ReadOnly => " · Read-Only",
                    };
                    let target_text = format!("Target: {}{}", state.target_label, perm_suffix);
                    let target_fg = match state.permission {
                        harness_core::targets::PermissionPreset::ReadOnly => theme::quad_colors()[3],
                        harness_core::targets::PermissionPreset::ConfirmMutating => theme::warn(),
                        harness_core::targets::PermissionPreset::FullAccess => {
                            if state.target_is_local {
                                theme::dim()
                            } else {
                                theme::quad_colors()[0]
                            }
                        }
                    };
                    if status_button(ui, &target_text, target_fg, state.targets_open)
                        .on_hover_text(
                            "Switch execution target (Local, Sandbox, Remote SSH, aura-serve) & permission preset · Ctrl+Shift+T",
                        )
                        .clicked()
                    {
                        action = Some(StatusBarAction::ToggleTargets);
                    }
                }

                // MCP / tools health summary
                if !ultra_compact {
                    sep_dot(ui);
                    let plugin_lbl = if compact {
                        format!("{}t", state.tool_count)
                    } else {
                        state.plugin_status.to_string()
                    };
                    let plugin_fg = if state.plugin_ok {
                        theme::dim()
                    } else {
                        theme::warn()
                    };
                    if status_button(ui, &plugin_lbl, plugin_fg, false)
                        .on_hover_text("Open MCP Patchbay & Plugins")
                        .clicked()
                    {
                        action = Some(StatusBarAction::OpenPlugins);
                    }
                }
            },
        );
    });

    action
}

fn sep_dot(ui: &mut Ui) {
    ui.label(RichText::new("·").color(theme::faint()).size(11.0));
}

fn status_button(ui: &mut Ui, label: &str, color: Color32, active: bool) -> egui::Response {
    let font = egui::FontId::proportional(11.0);
    let fg = if active { theme::accent() } else { color };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let pad = Vec2::new(6.5, 2.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + pad.x * 2.0, 20.0),
        Sense::click(),
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        if active {
            ui.painter()
                .rect_filled(rect, Rounding::same(5.0), theme::accent_soft());
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(rect, Rounding::same(5.0), theme::card_elevated());
        }
        ui.painter().galley(
            egui::pos2(rect.left() + pad.x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    resp
}
