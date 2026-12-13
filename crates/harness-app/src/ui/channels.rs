//! Unified Channels Hub (`View::Channels`).
//!
//! Connects directly to existing `~/.aura/` integrations (Telegram, Mattermost,
//! WhatsApp bridge, Email SMTP) plus custom Discord/Slack webhooks with live
//! health checks, zero raw-secret exposure, and 1-click chat reply forwarding.

use crate::theme;
use crate::ui::{self, TextEditSpec};
use egui::{Align, Color32, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use harness_core::channels::{
    ChannelKind, ChannelProbeResult, ChannelSendResult, ChannelSummary, WebhookChannel,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default)]
pub struct ChannelsHubState {
    pub channels: Vec<ChannelSummary>,
    pub selected_id: Option<String>,
    pub probing: BTreeSet<String>,
    pub probe_results: BTreeMap<String, ChannelProbeResult>,
    pub sending: bool,
    pub last_send: Option<ChannelSendResult>,
    pub compose_target: String,
    pub compose_subject: String,
    pub compose_body: String,
    pub adding_webhook: bool,
    pub new_hook_name: String,
    pub new_hook_url: String,
    pub new_hook_format: String,
}

impl ChannelsHubState {
    pub fn reload(&mut self) {
        self.channels = harness_core::channels::discover_channels();
        if self.new_hook_format.is_empty() {
            self.new_hook_format = "discord".into();
        }
        if let Some(sel) = self.selected_id.clone() {
            if self.channels.iter().any(|c| c.id == sel) {
                return;
            }
        }
        if let Some(first) = self
            .channels
            .iter()
            .find(|c| c.configured)
            .or_else(|| self.channels.first())
        {
            self.selected_id = Some(first.id.clone());
            self.compose_target = first.default_target.clone();
        }
    }

    pub fn select(&mut self, id: &str) {
        if let Some(ch) = self.channels.iter().find(|c| c.id == id) {
            self.selected_id = Some(ch.id.clone());
            self.compose_target = ch.default_target.clone();
            self.last_send = None;
        }
    }

    pub fn configured_count(&self) -> usize {
        self.channels.iter().filter(|c| c.configured).count()
    }

    /// Shorthand specs for Cron Studio's "Notify Channel" selector.
    pub fn notify_specs(&self) -> Vec<String> {
        let mut specs = Vec::new();
        for ch in &self.channels {
            if !ch.configured {
                continue;
            }
            match ch.kind {
                ChannelKind::Mattermost => {
                    if ch.targets.is_empty() {
                        specs.push("mattermost:agents".into());
                    } else {
                        for t in &ch.targets {
                            specs.push(format!("mattermost:{t}"));
                        }
                    }
                }
                _ => specs.push(ch.id.clone()),
            }
        }
        specs
    }
}

#[derive(Debug, Clone)]
pub enum ChannelsAction {
    Reload,
    ProbeOne(String),
    ProbeAll,
    Send {
        channel_id: String,
        target: String,
        subject: String,
        body: String,
    },
    LoadLastReply,
    AddWebhook(WebhookChannel),
    DeleteWebhook(String),
}

pub fn show(
    ui: &mut Ui,
    state: &mut ChannelsHubState,
    has_last_reply: bool,
) -> Option<ChannelsAction> {
    let mut action: Option<ChannelsAction> = None;
    let avail = ui.available_size();
    let left_w = 276.0_f32.min((avail.x * 0.36).max(220.0));
    let right_w = (avail.x - left_w - 14.0).max(280.0);
    let body_h = (avail.y - 8.0).max(240.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;

        // ── Left Pane: Discovered Channels Roster ─────────────────────────────
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CHANNELS")
                            .color(theme::faint())
                            .strong()
                            .size(10.5),
                    );
                    let cfg_n = state.configured_count();
                    pill(ui, &format!("{cfg_n} ready"), if cfg_n > 0 { theme::ok() } else { theme::dim() });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("↻").color(theme::dim()).size(13.0))
                                    .frame(false),
                            )
                            .on_hover_text("Rescan ~/.aura channel configs")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(ChannelsAction::Reload);
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let half = ((ui.available_width() - 6.0) * 0.5).max(95.0);
                    if ui
                        .add_sized(
                            Vec2::new(half, 28.0),
                            egui::Button::new(
                                RichText::new("Check all")
                                    .color(theme::on_accent())
                                    .strong()
                                    .size(11.5),
                            )
                            .fill(theme::accent())
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        action = Some(ChannelsAction::ProbeAll);
                    }
                    if ui
                        .add_sized(
                            Vec2::new(half, 28.0),
                            egui::Button::new(
                                RichText::new("+ Webhook")
                                    .color(theme::text())
                                    .size(11.5),
                            )
                            .fill(theme::card_elevated())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(6.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.adding_webhook = !state.adding_webhook;
                    }
                });

                if state.adding_webhook {
                    ui.add_space(8.0);
                    Frame::none()
                        .fill(theme::card())
                        .stroke(Stroke::new(1.0_f32, theme::border_strong()))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Add Discord / Slack Webhook")
                                    .color(theme::text())
                                    .strong()
                                    .size(12.0),
                            );
                            ui.add_space(4.0);
                            let _ = ui::text_edit(
                                ui,
                                &mut state.new_hook_name,
                                TextEditSpec::singleline().hint("Name (e.g. Discord Ops)"),
                            );
                            ui.add_space(4.0);
                            let _ = ui::text_edit(
                                ui,
                                &mut state.new_hook_url,
                                TextEditSpec::singleline()
                                    .hint("https://discord.com/api/webhooks/...")
                                    .password(true),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                for fmt in ["discord", "slack"] {
                                    if ui
                                        .selectable_label(state.new_hook_format == fmt, fmt)
                                        .clicked()
                                    {
                                        state.new_hook_format = fmt.into();
                                    }
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let can_add = !state.new_hook_name.trim().is_empty()
                                        && !state.new_hook_url.trim().is_empty();
                                    if ui
                                        .add_enabled(
                                            can_add,
                                            egui::Button::new(
                                                RichText::new("Save")
                                                    .color(theme::on_accent())
                                                    .strong()
                                                    .size(11.0),
                                            )
                                            .fill(theme::accent())
                                            .stroke(Stroke::NONE)
                                            .rounding(Rounding::same(5.0)),
                                        )
                                        .clicked()
                                    {
                                        let slug: String = state
                                            .new_hook_name
                                            .chars()
                                            .map(|c| {
                                                if c.is_ascii_alphanumeric() {
                                                    c.to_ascii_lowercase()
                                                } else {
                                                    '-'
                                                }
                                            })
                                            .collect();
                                        let hook = WebhookChannel {
                                            id: slug.trim_matches('-').to_string(),
                                            name: state.new_hook_name.trim().to_string(),
                                            url: state.new_hook_url.trim().to_string(),
                                            format: state.new_hook_format.clone(),
                                        };
                                        state.new_hook_name.clear();
                                        state.new_hook_url.clear();
                                        state.adding_webhook = false;
                                        action = Some(ChannelsAction::AddWebhook(hook));
                                    }
                                });
                            });
                        });
                }

                ui.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt("channels-roster-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let list = state.channels.clone();
                        for ch in &list {
                            let selected = state.selected_id.as_deref() == Some(ch.id.as_str());
                            let probe = state.probe_results.get(&ch.id);
                            let probing = state.probing.contains(&ch.id);
                            if channel_row(ui, ch, selected, probing, probe).clicked() {
                                state.select(&ch.id);
                            }
                            ui.add_space(4.0);
                        }
                    });
            },
        );

        // ── Right Pane: Channel Inspector & Live Quick Dispatch ───────────────
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("channels-detail-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let Some(ch) = state
                            .selected_id
                            .as_deref()
                            .and_then(|id| state.channels.iter().find(|c| c.id == id))
                            .cloned()
                        else {
                            return;
                        };

                        let probing = state.probing.contains(&ch.id);
                        let probe = state.probe_results.get(&ch.id).cloned();

                        // Row 1: Channel Title + Badges
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&ch.name)
                                    .color(theme::text())
                                    .strong()
                                    .size(17.0),
                            );
                            pill(ui, ch.kind.label(), kind_color(ch.kind));
                            pill(
                                ui,
                                if ch.configured { "Configured" } else { "Unconfigured" },
                                if ch.configured { theme::ok() } else { theme::dim() },
                            );
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!("Config source: {}", ch.config_source))
                                .color(theme::faint())
                                .monospace()
                                .size(11.0),
                        );

                        ui.add_space(8.0);

                        // Row 2: Actions wrapped cleanly
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui
                                .add_enabled(
                                    !probing,
                                    egui::Button::new(
                                        RichText::new(if probing {
                                            "Checking…"
                                        } else {
                                            "Test connection"
                                        })
                                        .color(theme::on_accent())
                                        .strong()
                                        .size(12.0),
                                    )
                                    .fill(theme::accent())
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(Vec2::new(0.0, 28.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                action = Some(ChannelsAction::ProbeOne(ch.id.clone()));
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Refresh config")
                                            .color(theme::text())
                                            .size(12.0),
                                    )
                                    .fill(theme::card_elevated())
                                    .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                    .rounding(Rounding::same(6.0))
                                    .min_size(Vec2::new(0.0, 28.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                action = Some(ChannelsAction::Reload);
                            }

                            if let Some(hook_id) = ch.id.strip_prefix("webhook:") {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Delete webhook")
                                                .color(theme::danger())
                                                .size(12.0),
                                        )
                                        .fill(theme::badge_fill(theme::danger()))
                                        .stroke(Stroke::new(1.0_f32, theme::danger()))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(0.0, 28.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = Some(ChannelsAction::DeleteWebhook(hook_id.to_string()));
                                }
                            }
                        });

                        if let Some(res) = probe {
                            ui.add_space(8.0);
                            let col = if res.ok { theme::ok() } else { theme::danger() };
                            Frame::none()
                                .fill(theme::badge_fill(col))
                                .stroke(Stroke::new(1.0_f32, col))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(Margin::symmetric(10.0, 6.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} ({} ms)",
                                            if res.ok { "✓" } else { "!" },
                                            res.summary,
                                            res.latency_ms
                                        ))
                                        .color(col)
                                        .size(11.5),
                                    );
                                });
                        }

                        ui.add_space(10.0);

                        // Integration details card (strictly secret-redacted)
                        Frame::none()
                            .fill(theme::card())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(12.0))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("CONNECTION SUMMARY")
                                        .color(theme::faint())
                                        .strong()
                                        .size(10.5),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&ch.detail)
                                            .color(theme::text_secondary())
                                            .monospace()
                                            .size(11.8),
                                    )
                                    .wrap(),
                                );
                                if !ch.targets.is_empty() {
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Quick targets:")
                                                .color(theme::dim())
                                                .size(11.0),
                                        );
                                        for t in &ch.targets {
                                            if ui
                                                .selectable_label(state.compose_target == *t, t)
                                                .clicked()
                                            {
                                                state.compose_target = t.clone();
                                            }
                                        }
                                    });
                                }
                            });

                        ui.add_space(12.0);

                        // Quick Dispatch composer card
                        Frame::none()
                            .fill(theme::card())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(12.0))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("LIVE DISPATCH")
                                        .color(theme::faint())
                                        .strong()
                                        .size(10.5),
                                );
                                ui.add_space(6.0);

                                if ch.kind != ChannelKind::Webhook {
                                    let target_lbl = match ch.kind {
                                        ChannelKind::Telegram => "Chat ID (blank = default_chat_id)",
                                        ChannelKind::Mattermost => "Channel (e.g. agents, town-square)",
                                        ChannelKind::WhatsApp => "Recipient contact or phone",
                                        ChannelKind::Email => "Recipient email (blank = self)",
                                        ChannelKind::Webhook => "",
                                    };
                                    ui.label(RichText::new(target_lbl).color(theme::dim()).size(11.0));
                                    ui.add_space(2.0);
                                    let _ = ui::text_edit(
                                        ui,
                                        &mut state.compose_target,
                                        TextEditSpec::singleline().hint(&ch.default_target).code(),
                                    );
                                    ui.add_space(6.0);
                                }

                                if ch.kind == ChannelKind::Email {
                                    ui.label(RichText::new("Subject").color(theme::dim()).size(11.0));
                                    ui.add_space(2.0);
                                    let _ = ui::text_edit(
                                        ui,
                                        &mut state.compose_subject,
                                        TextEditSpec::singleline().hint("Aura Harness Dispatch"),
                                    );
                                    ui.add_space(6.0);
                                }

                                ui.label(RichText::new("Message").color(theme::dim()).size(11.0));
                                ui.add_space(2.0);
                                let _ = ui::text_edit(
                                    ui,
                                    &mut state.compose_body,
                                    TextEditSpec::multiline()
                                        .hint("Write a message or click “Load last chat reply” to forward an AI answer…")
                                        .rows(5),
                                );

                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let can_send = ch.configured
                                        && !state.sending
                                        && !state.compose_body.trim().is_empty();
                                    if ui
                                        .add_enabled(
                                            can_send,
                                            egui::Button::new(
                                                RichText::new(if state.sending {
                                                    "Sending…"
                                                } else {
                                                    "Send message"
                                                })
                                                .color(theme::on_accent())
                                                .strong()
                                                .size(12.0),
                                            )
                                            .fill(theme::accent())
                                            .stroke(Stroke::NONE)
                                            .rounding(Rounding::same(6.0))
                                            .min_size(Vec2::new(0.0, 28.0)),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = Some(ChannelsAction::Send {
                                            channel_id: ch.id.clone(),
                                            target: state.compose_target.clone(),
                                            subject: state.compose_subject.clone(),
                                            body: state.compose_body.clone(),
                                        });
                                    }

                                    if ui
                                        .add_enabled(
                                            has_last_reply,
                                            egui::Button::new(
                                                RichText::new("Load last chat reply")
                                                    .color(theme::text())
                                                    .size(12.0),
                                            )
                                            .fill(theme::card_elevated())
                                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                            .rounding(Rounding::same(6.0))
                                            .min_size(Vec2::new(0.0, 28.0)),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = Some(ChannelsAction::LoadLastReply);
                                    }
                                });

                                if let Some(sent) = &state.last_send {
                                    ui.add_space(8.0);
                                    let col = if sent.ok { theme::ok() } else { theme::danger() };
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {}",
                                            if sent.ok { "✓" } else { "!" },
                                            sent.summary
                                        ))
                                        .color(col)
                                        .size(11.5),
                                    );
                                }
                            });
                    });
            },
        );
    });

    action
}

fn kind_color(kind: ChannelKind) -> Color32 {
    let q = theme::quad_colors();
    match kind {
        ChannelKind::Telegram => q[0],
        ChannelKind::Mattermost => q[3],
        ChannelKind::WhatsApp => theme::ok(),
        ChannelKind::Email => q[1],
        ChannelKind::Webhook => q[2],
    }
}

fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(theme::badge_fill(color))
        .stroke(Stroke::new(1.0_f32, color))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).strong().size(10.2));
        });
}

fn channel_row(
    ui: &mut Ui,
    ch: &ChannelSummary,
    selected: bool,
    probing: bool,
    probe: Option<&ChannelProbeResult>,
) -> egui::Response {
    let w = ui.available_width().max(150.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 54.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if selected {
            theme::card_elevated()
        } else if resp.hovered() {
            theme::card()
        } else {
            theme::panel()
        };
        let stroke_col = if selected {
            theme::border_strong()
        } else {
            theme::border_subtle()
        };
        p.rect(rect, Rounding::same(7.0), bg, Stroke::new(1.0_f32, stroke_col));

        let kcol = kind_color(ch.kind);
        let dot_col = if probing {
            theme::warn()
        } else if let Some(pr) = probe {
            if pr.ok { theme::ok() } else { theme::danger() }
        } else if ch.configured {
            theme::ok()
        } else {
            theme::faint()
        };

        if selected {
            p.rect_filled(
                egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, 38.0)),
                Rounding::same(1.5),
                kcol,
            );
        }

        let clip = rect.shrink2(Vec2::new(10.0, 5.0));
        let cp = p.with_clip_rect(clip);
        let badge = ch.kind.badge();
        let bg_g = cp.layout_no_wrap(badge.into(), egui::FontId::monospace(9.8), kcol);
        let bw = bg_g.size().x + 10.0;
        let brect = egui::Rect::from_min_size(
            egui::pos2(clip.max.x - bw, clip.min.y + 2.0),
            Vec2::new(bw, 16.0),
        );
        cp.rect_filled(brect, Rounding::same(4.0), theme::badge_fill(kcol));
        cp.galley(egui::pos2(brect.min.x + 5.0, brect.min.y + 2.0), bg_g, kcol);

        let name_clip = egui::Rect::from_min_max(
            clip.min,
            egui::pos2((brect.min.x - 6.0).max(clip.min.x + 24.0), clip.max.y),
        );
        let np = p.with_clip_rect(name_clip);
        np.circle_filled(egui::pos2(clip.min.x + 4.0, clip.min.y + 10.0), 3.2, dot_col);
        let title_g = np.layout_no_wrap(ch.name.clone(), egui::FontId::proportional(12.4), theme::text());
        np.galley(egui::pos2(clip.min.x + 13.0, clip.min.y + 3.0), title_g, theme::text());

        let sub_text = if probing {
            "Checking connectivity…".to_string()
        } else if let Some(pr) = probe {
            format!("{} ({}ms)", pr.summary, pr.latency_ms)
        } else {
            ch.detail.clone()
        };
        let sub_g = cp.layout_no_wrap(sub_text, egui::FontId::proportional(10.6), theme::dim());
        cp.galley(egui::pos2(clip.min.x + 13.0, clip.min.y + 26.0), sub_g, theme::dim());
    }
    resp
}
