//! Visual Automations & Cron Studio (`View::Cron`).
//!
//! Split-pane scheduler for Shell and AI Prompt jobs: interval/daily/weekly
//! builder + 5-field POSIX cron syntax with instant validation, channel dispatch
//! routing, 1-click Run Now, and structured Run History logs.

use crate::theme;
use crate::ui::{self, TextEditSpec};
use egui::{Align, Color32, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use harness_core::cron::{
    validate_cron_expr, AutomationAction, AutomationJob, CronSchedule,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default)]
pub struct CronStudioState {
    pub jobs: Vec<AutomationJob>,
    pub selected_id: Option<String>,
    pub draft: Option<AutomationJob>,
    pub dirty: bool,
    pub running_ids: BTreeSet<String>,
    pub notice: Option<String>,
}

impl CronStudioState {
    pub fn reload(&mut self) {
        self.jobs = harness_core::cron::load_jobs();
        if let Some(sel) = self.selected_id.clone() {
            if let Some(found) = self.jobs.iter().find(|j| j.id == sel) {
                if !self.dirty {
                    self.draft = Some(found.clone());
                }
                return;
            }
        }
        if let Some(first) = self.jobs.first() {
            self.selected_id = Some(first.id.clone());
            self.draft = Some(first.clone());
            self.dirty = false;
        } else {
            self.selected_id = None;
            self.draft = None;
            self.dirty = false;
        }
    }

    pub fn select(&mut self, id: &str) {
        if let Some(found) = self.jobs.iter().find(|j| j.id == id) {
            self.selected_id = Some(found.id.clone());
            self.draft = Some(found.clone());
            self.dirty = false;
        }
    }

    pub fn active_count(&self) -> usize {
        self.jobs.iter().filter(|j| j.enabled).count()
    }
}

#[derive(Debug, Clone)]
pub enum CronAction {
    Reload,
    SaveJob(AutomationJob),
    DeleteJob(String),
    ToggleEnabled(String),
    RunNow(AutomationJob),
}

pub fn show(
    ui: &mut Ui,
    state: &mut CronStudioState,
    channel_specs: &[String],
) -> Option<CronAction> {
    let mut action: Option<CronAction> = None;
    let avail = ui.available_size();
    let left_w = 264.0_f32.min((avail.x * 0.34).max(210.0));
    let right_w = (avail.x - left_w - 14.0).max(280.0);
    let body_h = (avail.y - 8.0).max(240.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;

        // ── Left Pane: Automations Roster ─────────────────────────────────────
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("AUTOMATIONS")
                            .color(theme::faint())
                            .strong()
                            .size(10.5),
                    );
                    let active = state.active_count();
                    let pill_col = if active > 0 { theme::ok() } else { theme::dim() };
                    pill(ui, &format!("{active} active"), pill_col);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("↻").color(theme::dim()).size(13.0))
                                    .frame(false),
                            )
                            .on_hover_text("Reload automations.json")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(CronAction::Reload);
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let half = ((ui.available_width() - 6.0) * 0.5).max(90.0);
                    if ui
                        .add_sized(
                            Vec2::new(half, 28.0),
                            egui::Button::new(
                                RichText::new("+ Shell job")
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
                        let id = format!("job-{}", chrono::Utc::now().timestamp_millis() % 100_000);
                        let job = AutomationJob::new_shell(
                            id.clone(),
                            "Workspace health check",
                            "git status --short && df -h .",
                        );
                        state.selected_id = Some(id);
                        state.draft = Some(job.clone());
                        state.dirty = false;
                        action = Some(CronAction::SaveJob(job));
                    }
                    if ui
                        .add_sized(
                            Vec2::new(half, 28.0),
                            egui::Button::new(
                                RichText::new("+ AI prompt")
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
                        let id = format!("ai-{}", chrono::Utc::now().timestamp_millis() % 100_000);
                        let job = AutomationJob::new_prompt(
                            id.clone(),
                            "Daily briefing",
                            "Summarize today's key repo priorities and open blockers in 5 concise bullet points.",
                        );
                        state.selected_id = Some(id);
                        state.draft = Some(job.clone());
                        state.dirty = false;
                        action = Some(CronAction::SaveJob(job));
                    }
                });

                ui.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt("cron-roster-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if state.jobs.is_empty() {
                            Frame::none()
                                .fill(theme::card())
                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::same(12.0))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                "No scheduled jobs yet.\nCreate a Shell job or AI Prompt automation above — runs in the background and can notify any channel.",
                                            )
                                            .color(theme::dim())
                                            .size(11.8),
                                        )
                                        .wrap(),
                                    );
                                });
                        } else {
                            let jobs_snapshot = state.jobs.clone();
                            for job in &jobs_snapshot {
                                let selected = state.selected_id.as_deref() == Some(job.id.as_str());
                                let running = state.running_ids.contains(&job.id);
                                if job_row(ui, job, selected, running).clicked() {
                                    state.select(&job.id);
                                }
                                ui.add_space(4.0);
                            }
                        }
                    });
            },
        );

        // ── Right Pane: Automation Editor & Run History ───────────────────────
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("cron-editor-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let Some(draft) = state.draft.as_mut() else {
                            Frame::none()
                                .fill(theme::card())
                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::same(18.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Automations & Cron Studio")
                                            .color(theme::text())
                                            .strong()
                                            .size(16.0),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(
                                            "Schedule recurring shell scripts or AI prompts with full 5-field cron support, inspect run logs, and forward results to Telegram, Mattermost, WhatsApp, Email, or Discord.",
                                        )
                                        .color(theme::dim())
                                        .size(12.5),
                                    );
                                });
                            return;
                        };

                        let running = state.running_ids.contains(&draft.id);
                        let valid_schedule = draft.schedule.validate();

                        // Header Row 1: Name + Badges
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(if draft.name.trim().is_empty() {
                                    "Untitled Automation"
                                } else {
                                    draft.name.as_str()
                                })
                                .color(theme::text())
                                .strong()
                                .size(17.0),
                            );
                            let kind_col = match draft.action {
                                AutomationAction::Shell { .. } => theme::quad_colors()[0],
                                AutomationAction::Prompt { .. } => theme::quad_colors()[3],
                            };
                            pill(ui, draft.action.kind_badge(), kind_col);
                            pill(
                                ui,
                                if draft.enabled { "Active" } else { "Paused" },
                                if draft.enabled { theme::ok() } else { theme::dim() },
                            );
                            if !draft.notify_channel.trim().is_empty() {
                                pill(ui, &format!("→ {}", draft.notify_channel), theme::quad_colors()[1]);
                            }
                        });

                        ui.add_space(6.0);

                        // Header Row 2: Action buttons cleanly wrapped
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui
                                .add_enabled(
                                    valid_schedule.is_ok(),
                                    egui::Button::new(
                                        RichText::new(if state.dirty { "Save changes" } else { "Save" })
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
                                state.dirty = false;
                                action = Some(CronAction::SaveJob(draft.clone()));
                            }

                            if ui
                                .add_enabled(
                                    !running,
                                    egui::Button::new(
                                        RichText::new(if running { "Running…" } else { "▶ Run now" })
                                            .color(theme::ok())
                                            .strong()
                                            .size(12.0),
                                    )
                                    .fill(theme::badge_fill(theme::ok()))
                                    .stroke(Stroke::new(1.0_f32, theme::ok()))
                                    .rounding(Rounding::same(6.0))
                                    .min_size(Vec2::new(0.0, 28.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                action = Some(CronAction::RunNow(draft.clone()));
                            }

                            let toggle_lbl = if draft.enabled { "Pause" } else { "Enable" };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(toggle_lbl)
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
                                draft.enabled = !draft.enabled;
                                state.dirty = false;
                                action = Some(CronAction::ToggleEnabled(draft.id.clone()));
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Delete")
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
                                action = Some(CronAction::DeleteJob(draft.id.clone()));
                            }
                        });

                        if let Some(msg) = &state.notice {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(msg)
                                    .color(theme::quad_colors()[0])
                                    .size(11.5),
                            );
                        }

                        ui.add_space(10.0);

                        // Configuration Card
                        Frame::none()
                            .fill(theme::card())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(12.0))
                            .show(ui, |ui| {
                                field_label(ui, "Automation Name");
                                if ui::text_edit(
                                    ui,
                                    &mut draft.name,
                                    TextEditSpec::singleline().hint("e.g. Morning Repo Digest"),
                                )
                                .changed()
                                {
                                    state.dirty = true;
                                }
                                ui.add_space(8.0);

                                // Schedule Builder
                                field_label(ui, "Schedule");
                                ui.horizontal_wrapped(|ui| {
                                    let cur_kind = match draft.schedule {
                                        CronSchedule::EveryMinutes { .. } => 0,
                                        CronSchedule::Daily { .. } => 1,
                                        CronSchedule::Weekly { .. } => 2,
                                        CronSchedule::CronExpr { .. } => 3,
                                    };
                                    for (lbl, idx) in [
                                        ("Every N min", 0u8),
                                        ("Daily", 1),
                                        ("Weekly", 2),
                                        ("Cron expr", 3),
                                    ] {
                                        if ui.selectable_label(cur_kind == idx, lbl).clicked() {
                                            draft.schedule = match idx {
                                                0 => CronSchedule::EveryMinutes { minutes: 30 },
                                                1 => CronSchedule::Daily { hour: 9, minute: 0 },
                                                2 => CronSchedule::Weekly {
                                                    weekday: 1,
                                                    hour: 9,
                                                    minute: 0,
                                                },
                                                _ => CronSchedule::CronExpr {
                                                    expr: "*/15 9-18 * * 1-5".into(),
                                                },
                                            };
                                            state.dirty = true;
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                                match &mut draft.schedule {
                                    CronSchedule::EveryMinutes { minutes } => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Every").color(theme::dim()).size(12.0));
                                            if ui
                                                .add(egui::DragValue::new(minutes).range(1..=1440))
                                                .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            ui.label(RichText::new("minutes").color(theme::dim()).size(12.0));
                                        });
                                    }
                                    CronSchedule::Daily { hour, minute } => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("At").color(theme::dim()).size(12.0));
                                            if ui.add(egui::DragValue::new(hour).range(0..=23)).changed() {
                                                state.dirty = true;
                                            }
                                            ui.label(RichText::new(":").color(theme::dim()));
                                            if ui.add(egui::DragValue::new(minute).range(0..=59)).changed() {
                                                state.dirty = true;
                                            }
                                            ui.label(RichText::new("local time").color(theme::dim()).size(11.5));
                                        });
                                    }
                                    CronSchedule::Weekly {
                                        weekday,
                                        hour,
                                        minute,
                                    } => {
                                        ui.horizontal_wrapped(|ui| {
                                            let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                                            for (i, d) in days.iter().enumerate() {
                                                if ui
                                                    .selectable_label(*weekday == i as u8, *d)
                                                    .clicked()
                                                {
                                                    *weekday = i as u8;
                                                    state.dirty = true;
                                                }
                                            }
                                            ui.add_space(6.0);
                                            if ui.add(egui::DragValue::new(hour).range(0..=23)).changed() {
                                                state.dirty = true;
                                            }
                                            ui.label(":");
                                            if ui.add(egui::DragValue::new(minute).range(0..=59)).changed() {
                                                state.dirty = true;
                                            }
                                        });
                                    }
                                    CronSchedule::CronExpr { expr } => {
                                        if ui::text_edit(
                                            ui,
                                            expr,
                                            TextEditSpec::singleline()
                                                .hint("min hour dom mon dow (e.g. */15 9-18 * * 1-5)")
                                                .code(),
                                        )
                                        .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        match validate_cron_expr(expr) {
                                            Ok(()) => {
                                                ui.label(
                                                    RichText::new("✓ Valid 5-field cron expression")
                                                        .color(theme::ok())
                                                        .size(11.0),
                                                );
                                            }
                                            Err(e) => {
                                                ui.label(
                                                    RichText::new(format!("! {e}"))
                                                        .color(theme::danger())
                                                        .size(11.0),
                                                );
                                            }
                                        }
                                    }
                                }

                                ui.add_space(10.0);

                                // Action editor
                                match &mut draft.action {
                                    AutomationAction::Shell { command, cwd } => {
                                        field_label(ui, "Shell Command (runs on active Execution Target)");
                                        if ui::text_edit(
                                            ui,
                                            command,
                                            TextEditSpec::multiline()
                                                .hint("echo 'hello from cron'")
                                                .rows(3)
                                                .code(),
                                        )
                                        .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        ui.add_space(6.0);
                                        field_label(ui, "Working Directory (optional, blank = current workspace)");
                                        if ui::text_edit(
                                            ui,
                                            cwd,
                                            TextEditSpec::singleline()
                                                .hint("/mnt/bigdata/aura-harness")
                                                .code(),
                                        )
                                        .changed()
                                        {
                                            state.dirty = true;
                                        }
                                    }
                                    AutomationAction::Prompt {
                                        prompt,
                                        model_id,
                                        blank_slate,
                                    } => {
                                        field_label(ui, "AI Prompt");
                                        if ui::text_edit(
                                            ui,
                                            prompt,
                                            TextEditSpec::multiline()
                                                .hint("What should Aura analyze or summarize on this schedule?")
                                                .rows(4),
                                        )
                                        .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        ui.add_space(6.0);
                                        field_label(ui, "Model Override (optional, blank = active composer model)");
                                        if ui::text_edit(
                                            ui,
                                            model_id,
                                            TextEditSpec::singleline().hint("deepseek-flash").code(),
                                        )
                                        .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        if ui
                                            .checkbox(blank_slate, "Run in Blank Slate clean room")
                                            .changed()
                                        {
                                            state.dirty = true;
                                        }
                                    }
                                }

                                ui.add_space(10.0);

                                // Channel notification routing
                                field_label(ui, "Notify Channel After Run (optional)");
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(draft.notify_channel.trim().is_empty(), "None")
                                        .clicked()
                                    {
                                        draft.notify_channel.clear();
                                        state.dirty = true;
                                    }
                                    for spec in channel_specs {
                                        let active = draft.notify_channel.trim() == spec.as_str();
                                        if ui.selectable_label(active, spec).clicked() {
                                            draft.notify_channel = spec.clone();
                                            state.dirty = true;
                                        }
                                    }
                                });
                            });

                        ui.add_space(12.0);

                        // Run History section
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("RUN HISTORY")
                                    .color(theme::faint())
                                    .strong()
                                    .size(10.5),
                            );
                            ui.label(
                                RichText::new(format!("{} total runs", draft.run_count))
                                    .color(theme::dim())
                                    .size(11.0),
                            );
                        });
                        ui.add_space(4.0);

                        if draft.history.is_empty() {
                            ui.label(
                                RichText::new("No runs recorded yet. Click “▶ Run now” to execute immediately.")
                                    .color(theme::dim())
                                    .size(11.5),
                            );
                        } else {
                            for log in &draft.history {
                                let col = if log.ok { theme::ok() } else { theme::danger() };
                                Frame::none()
                                    .fill(theme::card())
                                    .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                    .rounding(Rounding::same(7.0))
                                    .inner_margin(Margin::symmetric(10.0, 7.0))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(if log.ok { "● OK" } else { "● FAIL" })
                                                    .color(col)
                                                    .strong()
                                                    .size(11.0),
                                            );
                                            let ts = log
                                                .timestamp
                                                .with_timezone(&chrono::Local)
                                                .format("%Y-%m-%d %H:%M:%S")
                                                .to_string();
                                            ui.label(RichText::new(ts).color(theme::dim()).monospace().size(10.5));
                                            ui.label(
                                                RichText::new(format!("{} ms", log.duration_ms))
                                                    .color(theme::faint())
                                                    .monospace()
                                                    .size(10.5),
                                            );
                                            if let Some(n) = &log.notified_channel {
                                                pill(ui, n, theme::quad_colors()[1]);
                                            }
                                        });
                                        ui.add_space(3.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(log.output.trim())
                                                    .color(theme::text_secondary())
                                                    .monospace()
                                                    .size(11.2),
                                            )
                                            .wrap(),
                                        );
                                    });
                                ui.add_space(5.0);
                            }
                        }
                    });
            },
        );
    });

    action
}

fn field_label(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(theme::dim()).size(11.0).strong());
    ui.add_space(2.0);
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

fn job_row(ui: &mut Ui, job: &AutomationJob, selected: bool, running: bool) -> egui::Response {
    let w = ui.available_width().max(140.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::click());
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

        let dot_col = if running {
            theme::warn()
        } else if job.last_ok == Some(false) {
            theme::danger()
        } else if job.enabled {
            theme::ok()
        } else {
            theme::faint()
        };
        if selected {
            p.rect_filled(
                egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, 36.0)),
                Rounding::same(1.5),
                dot_col,
            );
        }

        let clip = rect.shrink2(Vec2::new(10.0, 5.0));
        let cp = p.with_clip_rect(clip);
        let badge = job.action.kind_badge();
        let badge_col = match job.action {
            AutomationAction::Shell { .. } => theme::quad_colors()[0],
            AutomationAction::Prompt { .. } => theme::quad_colors()[3],
        };
        let bg_g = cp.layout_no_wrap(badge.into(), egui::FontId::proportional(9.8), badge_col);
        let bw = bg_g.size().x + 10.0;
        let brect = egui::Rect::from_min_size(
            egui::pos2(clip.max.x - bw, clip.min.y + 2.0),
            Vec2::new(bw, 16.0),
        );
        cp.rect_filled(brect, Rounding::same(4.0), theme::badge_fill(badge_col));
        cp.galley(egui::pos2(brect.min.x + 5.0, brect.min.y + 2.0), bg_g, badge_col);

        let name_clip = egui::Rect::from_min_max(
            clip.min,
            egui::pos2((brect.min.x - 6.0).max(clip.min.x + 24.0), clip.max.y),
        );
        let np = p.with_clip_rect(name_clip);
        np.circle_filled(egui::pos2(clip.min.x + 4.0, clip.min.y + 10.0), 3.2, dot_col);
        let title_g = np.layout_no_wrap(
            job.name.clone(),
            egui::FontId::proportional(12.2),
            theme::text(),
        );
        np.galley(egui::pos2(clip.min.x + 13.0, clip.min.y + 3.0), title_g, theme::text());

        let status_tail = if running {
            "running…"
        } else if !job.enabled {
            "paused"
        } else if job.last_ok == Some(true) {
            "last ok"
        } else if job.last_ok == Some(false) {
            "last failed"
        } else {
            "armed"
        };
        let sub = format!("{} · {}", job.schedule.label(), status_tail);
        let sub_g = cp.layout_no_wrap(sub, egui::FontId::monospace(10.2), theme::dim());
        cp.galley(egui::pos2(clip.min.x + 13.0, clip.min.y + 25.0), sub_g, theme::dim());
    }
    resp
}
