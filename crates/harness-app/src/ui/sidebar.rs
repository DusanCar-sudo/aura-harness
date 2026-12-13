//! Collapsible Conversations Sidebar: New chat, Blank Slate clean-room chat,
//! unified Harness + `aura` CLI session browsing, live search filter,
//! recency buckets, and live per-session parallel execution badges.

use crate::theme;
use chrono::{Datelike, Local, NaiveDate};
use egui::{Align, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, Ui, Vec2};
use harness_core::session::{CliSessionHeader, SessionHeader};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionSourceFilter {
    #[default]
    All,
    Harness,
    Cli,
}

/// What the user did in the sidebar this frame.
#[derive(Debug, Clone)]
pub enum SidebarAction {
    NewSession,
    NewBlankSlate,
    Open(String),
    OpenCli(PathBuf),
    Delete(String),
    RenameRequest(String),
    Collapse,
}

pub struct SidebarState<'a> {
    pub sessions: &'a [SessionHeader],
    pub cli_sessions: &'a [CliSessionHeader],
    pub source_filter: &'a mut SessionSourceFilter,
    pub current_id: Option<&'a str>,
    pub search_query: &'a mut String,
    pub running_ids: &'a BTreeSet<String>,
    pub approval_ids: &'a BTreeSet<String>,
    pub unread_ids: &'a BTreeSet<String>,
}

pub fn show(ui: &mut Ui, state: &mut SidebarState<'_>) -> Option<SidebarAction> {
    let mut action = None;

    ui.add_space(4.0);
    // Compact studio section header: title, session count, and collapse button.
    let total_count = match *state.source_filter {
        SessionSourceFilter::All => state.sessions.len() + state.cli_sessions.len(),
        SessionSourceFilter::Harness => state.sessions.len(),
        SessionSourceFilter::Cli => state.cli_sessions.len(),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("CONVERSATIONS")
                .color(theme::faint())
                .strong()
                .size(10.5),
        );
        ui.label(
            RichText::new(format!("{total_count}"))
                .color(theme::dim())
                .monospace()
                .size(10.5),
        );
        if !state.running_ids.is_empty() {
            crate::ui::pill_badge(
                ui,
                &format!("{} live", state.running_ids.len()),
                theme::quad_colors()[0],
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::ui::ghost_button(ui, "«")
                .on_hover_text("Hide conversations sidebar · Ctrl+\\")
                .clicked()
            {
                action = Some(SidebarAction::Collapse);
            }
        });
    });
    ui.add_space(4.0);
    theme::stripes_height(ui, ui.available_width(), 2.0);
    ui.add_space(8.0);

    // Primary New Chat + Blank Slate dual buttons.
    {
        let avail = ui.available_width();
        let gap = 6.0;
        let blank_w = 72.0;
        let new_w = (avail - blank_w - gap).max(96.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(new_w, 30.0), Sense::click());
            let resp = resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Start a fresh conversation · Ctrl+N");
            if ui.is_rect_visible(rect) {
                let press_t = ui.ctx().animate_bool_with_time(
                    resp.id.with("new-chat-press"),
                    resp.is_pointer_button_down_on(),
                    0.08,
                );
                let draw_rect = rect
                    .shrink(1.2 * press_t)
                    .translate(Vec2::new(0.0, 0.7 * press_t));
                let fill = if press_t > 0.1 {
                    theme::field()
                } else if resp.hovered() {
                    theme::card_elevated()
                } else {
                    theme::card()
                };
                let stroke = if resp.hovered() || press_t > 0.1 {
                    theme::accent()
                } else {
                    theme::badge_stroke(theme::accent())
                };
                ui.painter()
                    .rect_filled(draw_rect, Rounding::same(7.0), fill);
                ui.painter().rect_stroke(
                    draw_rect,
                    Rounding::same(7.0),
                    Stroke::new(1.0_f32, stroke),
                );
                ui.painter().text(
                    draw_rect.left_center() + Vec2::new(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "+ New chat",
                    egui::FontId::proportional(12.4),
                    theme::text(),
                );
                if new_w >= 138.0 {
                    ui.painter().text(
                        draw_rect.right_center() - Vec2::new(8.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        "Ctrl+N",
                        egui::FontId::monospace(9.8),
                        theme::dim(),
                    );
                }
            }
            if resp.clicked() {
                action = Some(SidebarAction::NewSession);
            }

            let violet = theme::quad_colors()[3];
            let (b_rect, b_resp) =
                ui.allocate_exact_size(Vec2::new(blank_w, 30.0), Sense::click());
            let b_resp = b_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(
                    "New Blank Slate clean-room chat (no memory, AURA.md, or skills) · Ctrl+Shift+N",
                );
            if ui.is_rect_visible(b_rect) {
                let fill = if b_resp.hovered() {
                    theme::badge_fill(violet)
                } else {
                    theme::card()
                };
                let stroke = if b_resp.hovered() {
                    violet
                } else {
                    theme::badge_stroke(violet)
                };
                ui.painter()
                    .rect_filled(b_rect, Rounding::same(7.0), fill);
                ui.painter().rect_stroke(
                    b_rect,
                    Rounding::same(7.0),
                    Stroke::new(1.0_f32, stroke),
                );
                ui.painter().text(
                    b_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "◇ Blank",
                    egui::FontId::proportional(11.6),
                    violet,
                );
            }
            if b_resp.clicked() {
                action = Some(SidebarAction::NewBlankSlate);
            }
        });
    }

    ui.add_space(6.0);
    // Source filter segmented tabs: All | Harness | CLI
    let cli_lbl = if state.cli_sessions.is_empty() {
        "CLI".to_string()
    } else {
        format!("CLI ({})", state.cli_sessions.len())
    };
    crate::ui::segmented_tabs(
        ui,
        state.source_filter,
        &[
            (SessionSourceFilter::All, "All"),
            (SessionSourceFilter::Harness, "Desktop"),
            (SessionSourceFilter::Cli, cli_lbl.as_str()),
        ],
    );

    ui.add_space(6.0);
    // Inset session search filter (explicit 20px row height so right_to_left never expands vertically).
    egui::Frame::none()
        .fill(theme::field())
        .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            let has_q = !state.search_query.is_empty();
            let row_w = ui.available_width().max(60.0);
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 20.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if has_q
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("✕").color(theme::dim()).size(10.5),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Clear search")
                            .clicked()
                    {
                        state.search_query.clear();
                    }
                    let w = ui.available_width().max(40.0);
                    crate::ui::text_edit(
                        ui,
                        state.search_query,
                        crate::ui::TextEditSpec::singleline()
                            .hint("Filter chats…")
                            .frame(false)
                            .width(w),
                    );
                },
            );
        });
    ui.add_space(8.0);

    let today = Local::now().date_naive();
    let show_harness = matches!(
        *state.source_filter,
        SessionSourceFilter::All | SessionSourceFilter::Harness
    );
    let show_cli = matches!(
        *state.source_filter,
        SessionSourceFilter::All | SessionSourceFilter::Cli
    );
    let buckets = if show_harness {
        bucket_sessions(state.sessions, state.search_query, today)
    } else {
        Vec::new()
    };
    let q_low = state.search_query.trim().to_ascii_lowercase();
    let cli_filtered: Vec<&CliSessionHeader> = if show_cli {
        state
            .cli_sessions
            .iter()
            .filter(|c| {
                // Skip CLI entries already imported as native `cli-<id>` sessions when in All view.
                let imported_id = format!("cli-{}", c.id);
                if *state.source_filter == SessionSourceFilter::All
                    && state.sessions.iter().any(|s| s.id == imported_id)
                {
                    return false;
                }
                q_low.is_empty()
                    || c.title.to_ascii_lowercase().contains(&q_low)
                    || c.project_label.to_ascii_lowercase().contains(&q_low)
            })
            .collect()
    } else {
        Vec::new()
    };

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if buckets.is_empty() && cli_filtered.is_empty() {
                ui.add_space(16.0);
                let msg = if state.search_query.trim().is_empty() {
                    "No conversations yet.".to_string()
                } else {
                    format!("No chats match “{}”.", state.search_query.trim())
                };
                ui.label(RichText::new(msg).color(theme::faint()).italics().small());
                return;
            }
            for (b_idx, (label, items)) in buckets.iter().enumerate() {
                if b_idx > 0 {
                    ui.add_space(8.0);
                }
                ui.label(
                    RichText::new(*label)
                        .color(theme::faint())
                        .strong()
                        .size(10.0),
                );
                ui.add_space(2.0);
                for header in items {
                    let selected = state.current_id == Some(header.id.as_str());
                    let is_running = state.running_ids.contains(&header.id);
                    let needs_appr = state.approval_ids.contains(&header.id);
                    let is_unread = state.unread_ids.contains(&header.id);
                    if let Some(act) =
                        session_row(ui, header, selected, is_running, needs_appr, is_unread)
                    {
                        action = Some(act);
                    }
                }
            }
            if !cli_filtered.is_empty() {
                if !buckets.is_empty() {
                    ui.add_space(10.0);
                }
                ui.label(
                    RichText::new("AURA CLI SESSIONS (~/.aura/sessions)")
                        .color(theme::faint())
                        .strong()
                        .size(10.0),
                );
                ui.add_space(2.0);
                for cli in cli_filtered {
                    if let Some(act) = cli_session_row(ui, cli) {
                        action = Some(act);
                    }
                }
            }
        });

    action
}

/// Filter sessions case-insensitively by `query` and group them by calendar recency.
pub fn bucket_sessions<'a>(
    sessions: &'a [SessionHeader],
    query: &str,
    today: NaiveDate,
) -> Vec<(&'static str, Vec<&'a SessionHeader>)> {
    let q = query.trim().to_ascii_lowercase();
    let mut today_list = Vec::new();
    let mut yesterday_list = Vec::new();
    let mut week_list = Vec::new();
    let mut earlier_list = Vec::new();

    for header in sessions {
        if !q.is_empty() {
            let title = if header.title.trim().is_empty() {
                "(untitled)"
            } else {
                header.title.trim()
            };
            if !title.to_ascii_lowercase().contains(&q) {
                continue;
            }
        }
        let d = header.created.with_timezone(&Local).date_naive();
        let days = (today - d).num_days();
        if days <= 0 && d.year() == today.year() && d.ordinal() == today.ordinal() {
            today_list.push(header);
        } else if days == 1 {
            yesterday_list.push(header);
        } else if (2..=7).contains(&days) {
            week_list.push(header);
        } else {
            earlier_list.push(header);
        }
    }

    let mut out = Vec::new();
    if !today_list.is_empty() {
        out.push(("TODAY", today_list));
    }
    if !yesterday_list.is_empty() {
        out.push(("YESTERDAY", yesterday_list));
    }
    if !week_list.is_empty() {
        out.push(("PREVIOUS 7 DAYS", week_list));
    }
    if !earlier_list.is_empty() {
        out.push(("EARLIER", earlier_list));
    }
    out
}

fn cli_session_row(ui: &mut Ui, cli: &CliSessionHeader) -> Option<SidebarAction> {
    let width = ui.available_width();
    let height = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{}\nCLI project: {}\nClick to open & continue in Aura Harness",
            cli.title, cli.project_label
        ));
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, Rounding::same(6.0), theme::card());
        }
        let gold = theme::quad_colors()[1];
        let badge = Rect::from_min_size(
            Pos2::new(rect.right() - 32.0, rect.center().y - 7.5),
            Vec2::new(26.0, 15.0),
        );
        ui.painter()
            .rect_filled(badge, Rounding::same(4.0), theme::badge_fill(gold));
        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            "CLI",
            egui::FontId::monospace(9.0),
            gold,
        );
        let clip = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.top()),
            Pos2::new((badge.left() - 6.0).max(rect.left() + 24.0), rect.bottom()),
        );
        ui.painter().with_clip_rect(clip).text(
            Pos2::new(rect.left() + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &cli.title,
            egui::FontId::proportional(12.2),
            if resp.hovered() {
                theme::text()
            } else {
                theme::text_secondary()
            },
        );
    }
    if resp.clicked() {
        Some(SidebarAction::OpenCli(cli.path.clone()))
    } else {
        None
    }
}

fn session_row(
    ui: &mut Ui,
    header: &SessionHeader,
    selected: bool,
    is_running: bool,
    needs_approval: bool,
    is_unread: bool,
) -> Option<SidebarAction> {
    let mut action = None;
    let width = ui.available_width();
    let height = 30.0;
    let id = ui.make_persistent_id(("session-row", header.id.as_str()));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());

    let pointer_in_row = ui.rect_contains_pointer(rect);
    let has_status_dot = is_running || needs_approval || is_unread || header.blank_slate;
    let right_reserve = if pointer_in_row {
        46.0
    } else if header.source == "cli" {
        36.0
    } else if has_status_dot {
        22.0
    } else {
        0.0
    };
    let main_rect = Rect::from_min_max(
        rect.min,
        Pos2::new(
            (rect.right() - if pointer_in_row { 46.0 } else { 0.0 }).max(rect.left() + 24.0),
            rect.bottom(),
        ),
    );
    let mut tip = if header.title.trim().is_empty() {
        "(untitled)".to_string()
    } else {
        header.title.trim().to_string()
    };
    if header.blank_slate {
        tip.push_str("  [Blank Slate · isolated]");
    }
    if is_running {
        tip.push_str("\n● Running in parallel");
    } else if needs_approval {
        tip.push_str("\n! Waiting for tool approval");
    } else if is_unread {
        tip.push_str("\n● Finished in background");
    }
    tip.push_str("\nClick to open · double-click or right-click to rename");

    let main_resp = ui
        .interact(main_rect, id.with("open"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);

    if ui.is_rect_visible(rect) {
        if selected || pointer_in_row {
            let fill = if selected {
                theme::accent_soft()
            } else {
                theme::card()
            };
            ui.painter()
                .rect_filled(rect, Rounding::same(6.0), fill);
            if selected {
                let bar = Rect::from_min_max(
                    Pos2::new(rect.left() + 1.5, rect.top() + 6.0),
                    Pos2::new(rect.left() + 4.0, rect.bottom() - 6.0),
                );
                let bar_col = if header.blank_slate {
                    theme::quad_colors()[3]
                } else {
                    theme::accent()
                };
                ui.painter().rect_filled(bar, Rounding::same(1.5), bar_col);
            }
        }

        let mut left_pad = if selected { 10.0 } else { 8.0 };
        if header.blank_slate {
            ui.painter().text(
                Pos2::new(rect.left() + left_pad, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "◇",
                egui::FontId::proportional(11.0),
                theme::quad_colors()[3],
            );
            left_pad += 13.0;
        }

        let title = if header.title.trim().is_empty() {
            "(untitled)"
        } else {
            header.title.trim()
        };
        let text_clip = Rect::from_min_max(
            Pos2::new(rect.left() + left_pad, rect.top()),
            Pos2::new(
                (rect.right() - right_reserve - 6.0).max(rect.left() + left_pad),
                rect.bottom(),
            ),
        );
        let text_col = if selected || pointer_in_row {
            theme::text()
        } else {
            theme::text_secondary()
        };
        ui.painter().with_clip_rect(text_clip).text(
            Pos2::new(rect.left() + left_pad, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(12.6),
            text_col,
        );

        // Right telemetry badge when not hovered (hover swaps in rename/delete buttons).
        if !pointer_in_row {
            if needs_approval {
                ui.painter().text(
                    Pos2::new(rect.right() - 10.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "!",
                    egui::FontId::proportional(12.0),
                    theme::warn(),
                );
            } else if is_running {
                let pulse = (((ui.input(|i| i.time) * 4.0).sin() + 1.0) * 0.5) as f32;
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
                ui.painter().circle_filled(
                    Pos2::new(rect.right() - 12.0, rect.center().y),
                    3.2 + pulse * 0.8,
                    theme::quad_colors()[0].gamma_multiply(0.55 + pulse * 0.45),
                );
            } else if is_unread {
                ui.painter().circle_filled(
                    Pos2::new(rect.right() - 12.0, rect.center().y),
                    3.3,
                    theme::quad_colors()[0],
                );
            } else if header.source == "cli" {
                let gold = theme::quad_colors()[1];
                let badge = Rect::from_min_size(
                    Pos2::new(rect.right() - 32.0, rect.center().y - 7.0),
                    Vec2::new(26.0, 14.0),
                );
                ui.painter()
                    .rect_filled(badge, Rounding::same(4.0), theme::badge_fill(gold));
                ui.painter().text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    "CLI",
                    egui::FontId::monospace(8.8),
                    gold,
                );
            }
        }
    }

    if pointer_in_row {
        let del_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 24.0, rect.center().y - 10.0),
            Vec2::splat(20.0),
        );
        let ren_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 45.0, rect.center().y - 10.0),
            Vec2::splat(20.0),
        );
        let ren_resp = ui
            .interact(ren_rect, id.with("ren"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Rename conversation");
        let del_resp = ui
            .interact(del_rect, id.with("del"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Delete conversation");

        if ui.is_rect_visible(rect) {
            if ren_resp.hovered() {
                ui.painter()
                    .rect_filled(ren_rect, Rounding::same(4.0), theme::card_elevated());
            }
            ui.painter().text(
                ren_rect.center(),
                egui::Align2::CENTER_CENTER,
                "✎",
                egui::FontId::proportional(11.5),
                if ren_resp.hovered() {
                    theme::accent()
                } else {
                    theme::dim()
                },
            );
            if del_resp.hovered() {
                ui.painter().rect_filled(
                    del_rect,
                    Rounding::same(4.0),
                    theme::badge_fill(theme::danger()),
                );
            }
            ui.painter().text(
                del_rect.center(),
                egui::Align2::CENTER_CENTER,
                "✕",
                egui::FontId::proportional(11.0),
                if del_resp.hovered() {
                    theme::danger()
                } else {
                    theme::dim()
                },
            );
        }
        if ren_resp.clicked() {
            action = Some(SidebarAction::RenameRequest(header.id.clone()));
        } else if del_resp.clicked() {
            action = Some(SidebarAction::Delete(header.id.clone()));
        }
    }

    if action.is_none() {
        if main_resp.double_clicked() {
            action = Some(SidebarAction::RenameRequest(header.id.clone()));
        } else if main_resp.clicked() {
            action = Some(SidebarAction::Open(header.id.clone()));
        }
    }

    main_resp.context_menu(|ui| {
        if ui.button("✎  Rename").clicked() {
            action = Some(SidebarAction::RenameRequest(header.id.clone()));
            ui.close_menu();
        }
        if ui.button("✕  Delete").clicked() {
            action = Some(SidebarAction::Delete(header.id.clone()));
            ui.close_menu();
        }
    });

    action
}

/// Keep sidebar rows to one readable line without losing the tail.
#[allow(dead_code)]
fn short_title(title: &str) -> String {
    const MAX: usize = 26;
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return "(untitled)".to_string();
    }
    let mut out: String = trimmed.chars().take(MAX).collect();
    if trimmed.chars().count() > MAX {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn mk_header(id: &str, title: &str, days_ago: i64) -> SessionHeader {
        SessionHeader {
            id: id.into(),
            title: title.into(),
            created: Utc::now() - Duration::days(days_ago),
            blank_slate: false,
            profile_id: String::new(),
            source: "harness".into(),
        }
    }

    #[test]
    fn shortens_long_titles() {
        assert_eq!(short_title("hi"), "hi");
        assert_eq!(short_title(""), "(untitled)");
        let long = "a".repeat(40);
        let out = short_title(&long);
        assert!(out.ends_with('…'));
        assert_eq!(out.chars().count(), 27);
    }

    #[test]
    fn buckets_sessions_by_recency_and_filters_case_insensitively() {
        let sessions = vec![
            mk_header("1", "Aura Circle Design", 0),
            mk_header("2", "Hermes Benchmark", 1),
            mk_header("3", "Kilo Pool Fix", 4),
            mk_header("4", "Old Prototype", 20),
            mk_header("5", "", 0),
        ];
        let today = Local::now().date_naive();
        let all = bucket_sessions(&sessions, "", today);
        let labels: Vec<&str> = all.iter().map(|(l, _)| *l).collect();
        assert_eq!(
            labels,
            vec!["TODAY", "YESTERDAY", "PREVIOUS 7 DAYS", "EARLIER"]
        );
        assert_eq!(all[0].1.len(), 2);

        let filtered = bucket_sessions(&sessions, "hermes", today);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].0, "YESTERDAY");
        assert_eq!(filtered[0].1[0].id, "2");

        let untitled = bucket_sessions(&sessions, "UNTITLED", today);
        assert_eq!(untitled.len(), 1);
        assert_eq!(untitled[0].1[0].id, "5");
    }
}
