//! Composer: text entry, attachments, model/effort pickers, send/stop.

use crate::theme;
use egui::{Key, RichText, Ui};
use harness_core::attach::Attachment;
use harness_core::config::{EffortChoice, ModelChoice};

/// What the user did in the composer this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerAction {
    Send,
    Stop,
    Attach,
    RemoveAttachment(usize),
    OpenModelFactory,
    ToggleMic,
}

/// Microphone state shown in the composer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceStatus {
    #[default]
    Idle,
    Recording,
    Transcribing,
}

pub struct ComposerState<'a> {
    pub draft: &'a mut String,
    pub attachments: &'a [Attachment],
    pub model: &'a mut ModelChoice,
    pub effort: &'a mut EffortChoice,
    pub selected_model: Option<String>,
    pub busy: bool,
    pub tool_count: usize,
    pub voice: VoiceStatus,
    pub recording_secs: Option<f32>,
    /// Put the caret in the text box this frame (launch, after Send/Stop, new chat).
    pub request_focus: bool,
}

pub fn show(ui: &mut Ui, state: &mut ComposerState<'_>) -> Option<ComposerAction> {
    let mut action = None;
    let focus_flag_id = egui::Id::new("composer-has-focus");
    let was_focused: bool = ui.memory(|m| m.data.get_temp(focus_flag_id)).unwrap_or(false);

    let focus_t = ui.ctx().animate_bool(focus_flag_id.with("anim"), was_focused);
    let border_color = if state.voice == VoiceStatus::Recording {
        theme::danger()
    } else {
        let idle = theme::border_strong();
        let active = theme::accent().gamma_multiply(0.82);
        let lerp = |a: u8, b: u8| ((a as f32) + (b as f32 - a as f32) * focus_t).round() as u8;
        egui::Color32::from_rgba_unmultiplied(
            lerp(idle.r(), active.r()),
            lerp(idle.g(), active.g()),
            lerp(idle.b(), active.b()),
            lerp(idle.a(), active.a()),
        )
    };
    let border_w = 1.0 + focus_t * 0.35;

    // Unified inset Composer Capsule: attachments, frameless input, and control bar
    // live inside a single cohesive container with concentric corner radii.
    egui::Frame::none()
        .fill(theme::field())
        .stroke(egui::Stroke::new(border_w, border_color))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin::symmetric(13.0, 10.0))
        .show(ui, |ui| {
            if !state.attachments.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                    for (i, att) in state.attachments.iter().enumerate() {
                        let kind = if att.is_image() { "IMG" } else { "FILE" };
                        egui::Frame::none()
                            .fill(theme::card())
                            .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(egui::Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(7.0, 3.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    ui.label(
                                        RichText::new(kind)
                                            .color(theme::accent())
                                            .monospace()
                                            .size(10.0)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(short_path(&att.path))
                                            .color(theme::text_secondary())
                                            .size(11.5),
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("✕").color(theme::dim()).size(10.5),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Remove attachment")
                                        .clicked()
                                    {
                                        action = Some(ComposerAction::RemoveAttachment(i));
                                    }
                                });
                            });
                    }
                });
                ui.add_space(4.0);
            }

            let hint = if state.busy {
                "Agent is working…  (type your next prompt or click Stop)"
            } else {
                "Ask anything, @file, or /command…  (Enter to send · Shift+Enter for newline · drop files)"
            };

            let response = crate::ui::text_edit(
                ui,
                state.draft,
                crate::ui::TextEditSpec::multiline()
                    .hint(hint)
                    .rows(2)
                    .frame(false)
                    .width(f32::INFINITY),
            );
            if state.request_focus {
                response.request_focus();
            }
            let now_focused = response.has_focus();
            ui.memory_mut(|m| m.data.insert_temp(focus_flag_id, now_focused));

            // Enter sends; Shift+Enter inserts a newline.
            if now_focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                action = Some(ComposerAction::Send);
            }

            ui.add_space(4.0);
            // Place Send/Stop FIRST on the right so narrow center columns wrap
            // left-hand controls cleanly without ever colliding with Send.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if state.busy {
                    let stop = egui::Button::new(
                        RichText::new("■  Stop")
                            .color(egui::Color32::WHITE)
                            .strong()
                            .size(12.5),
                    )
                    .fill(theme::danger())
                    .stroke(egui::Stroke::NONE)
                    .rounding(egui::Rounding::same(7.0))
                    .min_size(egui::vec2(72.0, 26.0));
                    if ui
                        .add(stop)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        action = Some(ComposerAction::Stop);
                    }
                } else {
                    let can_send = is_sendable(state.draft, state.attachments.len());
                    let send_lbl = if ui.available_width() < 260.0 {
                        "Send"
                    } else {
                        "Send  ↵"
                    };
                    if crate::ui::primary_button(ui, send_lbl, can_send).clicked() {
                        action = Some(ComposerAction::Send);
                    }
                }

                let remain = ui.available_width().max(40.0);
                let skinny = remain < 230.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(remain, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        ui.spacing_mut().item_spacing.x = if skinny { 3.0 } else { 5.0 };
                        let attach_lbl = if skinny { "+" } else { "+ Attach" };
                        if crate::ui::ghost_button(ui, attach_lbl)
                            .on_hover_text(
                                "Attach text or image files (or drop them onto the window)",
                            )
                            .clicked()
                        {
                            action = Some(ComposerAction::Attach);
                        }

                        match state.voice {
                            VoiceStatus::Idle => {
                                let mic_lbl = if skinny { "🎤" } else { "🎤 Mic" };
                                if crate::ui::ghost_button(ui, mic_lbl)
                                    .on_hover_text(
                                        "Record speech and transcribe into the composer",
                                    )
                                    .clicked()
                                {
                                    action = Some(ComposerAction::ToggleMic);
                                }
                            }
                            VoiceStatus::Recording => {
                                let label = match state.recording_secs {
                                    Some(secs) => format!("● Stop {secs:.0}s"),
                                    None => "● Stop mic".to_string(),
                                };
                                if crate::ui::clickable_pill(ui, &label, theme::danger(), false)
                                    .on_hover_text("Stop recording and transcribe")
                                    .clicked()
                                {
                                    action = Some(ComposerAction::ToggleMic);
                                }
                            }
                            VoiceStatus::Transcribing => {
                                crate::ui::pill_badge(ui, "Transcribing…", theme::warn());
                            }
                        }

                        let current = state
                            .selected_model
                            .as_deref()
                            .unwrap_or_else(|| model_label(*state.model));
                        let current_name = harness_core::models::display_name(current);
                        let prov = harness_core::models::provider_for_model(current);
                        let compact_bar = remain < 500.0;
                        let max_chars = if skinny {
                            7
                        } else if remain < 390.0 {
                            11
                        } else if compact_bar {
                            15
                        } else {
                            26
                        };
                        let short_model = if current_name.chars().count() > max_chars {
                            let cut: String = current_name.chars().take(max_chars).collect();
                            format!("{cut}…")
                        } else {
                            current_name
                        };
                        let model_pill_label = if skinny {
                            format!("◆ {short_model}")
                        } else if compact_bar {
                            format!("◆ {short_model} ▾")
                        } else {
                            format!("◆ {short_model} · {prov} ▾")
                        };
                        if crate::ui::clickable_pill(ui, &model_pill_label, theme::accent(), true)
                            .on_hover_text(format!(
                                "Active model: {current}\nTools ready: {}\nClick to open the Provider & Model Factory",
                                state.tool_count
                            ))
                            .clicked()
                        {
                            action = Some(ComposerAction::OpenModelFactory);
                        }

                        if !skinny {
                            let effort_w = if compact_bar { 64.0 } else { 86.0 };
                            let effort_txt = if compact_bar {
                                match *state.effort {
                                    EffortChoice::None => "off",
                                    EffortChoice::Low => "low",
                                    EffortChoice::High => "high",
                                    EffortChoice::Max => "max",
                                }
                            } else {
                                effort_label(*state.effort)
                            };
                            egui::ComboBox::from_id_salt("effort-picker")
                                .width(effort_w)
                                .selected_text(
                                    RichText::new(effort_txt)
                                        .color(theme::text_secondary())
                                        .size(11.5),
                                )
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        state.effort,
                                        EffortChoice::None,
                                        "thinking off",
                                    );
                                    ui.selectable_value(
                                        state.effort,
                                        EffortChoice::Low,
                                        "effort: low",
                                    );
                                    ui.selectable_value(
                                        state.effort,
                                        EffortChoice::High,
                                        "effort: high",
                                    );
                                    ui.selectable_value(
                                        state.effort,
                                        EffortChoice::Max,
                                        "effort: max",
                                    );
                                });
                        }
                    },
                );
            });
        });

    action
}

fn model_label(m: ModelChoice) -> &'static str {
    match m {
        ModelChoice::Flash => "deepseek-flash",
        ModelChoice::V4Pro => "deepseek-v4-pro",
    }
}

fn effort_label(e: EffortChoice) -> &'static str {
    match e {
        EffortChoice::None => "thinking off",
        EffortChoice::Low => "effort: low",
        EffortChoice::High => "effort: high",
        EffortChoice::Max => "effort: max",
    }
}

/// Middle-truncate a path so the filename stays visible.
fn short_path(path: &str) -> String {
    const MAX: usize = 42;
    if path.chars().count() <= MAX {
        return path.to_string();
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("…/{name}")
}

/// True when the draft has something worth sending.
pub fn is_sendable(draft: &str, attachments: usize) -> bool {
    !draft.trim().is_empty() || attachments > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sendable_needs_text_or_attachment() {
        assert!(!is_sendable("", 0));
        assert!(!is_sendable("   \n ", 0));
        assert!(is_sendable("hi", 0));
        assert!(is_sendable("", 1));
    }

    #[test]
    fn shortens_deep_paths() {
        let p = format!("/home/dusan/{}/notes.md", "a".repeat(60));
        let out = short_path(&p);
        assert!(out.starts_with('…'));
        assert!(out.ends_with("notes.md"));
        assert_eq!(short_path("/tmp/x.txt"), "/tmp/x.txt");
    }

    /// Run one egui frame with the composer and report whether a widget holds focus.
    fn composer_holds_focus_after_frame(request_focus: bool) -> bool {
        let ctx = egui::Context::default();
        let mut draft = String::new();
        let mut model = ModelChoice::V4Pro;
        let mut effort = EffortChoice::Max;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(
                    ui,
                    &mut ComposerState {
                        draft: &mut draft,
                        attachments: &[],
                        model: &mut model,
                        effort: &mut effort,
                        selected_model: None,
                        busy: false,
                        tool_count: 0,
                        voice: VoiceStatus::Idle,
                        recording_secs: None,
                        request_focus,
                    },
                );
            });
        });
        ctx.memory(|m| m.focused().is_some())
    }

    #[test]
    fn composer_takes_focus_only_when_asked() {
        assert!(composer_holds_focus_after_frame(true));
        assert!(!composer_holds_focus_after_frame(false));
    }

    #[test]
    fn labels_match_api_model_ids() {
        assert_eq!(model_label(ModelChoice::Flash), "deepseek-flash");
        assert_eq!(model_label(ModelChoice::V4Pro), "deepseek-v4-pro");
        assert_eq!(effort_label(EffortChoice::None), "thinking off");
    }
}
