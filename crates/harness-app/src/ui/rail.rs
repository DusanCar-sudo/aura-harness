//! Left Activity Rail (48px): canonical Aura Circle medallion + animated working pulse,
//! primary studio navigation, theme quick-switcher popover, and Settings trigger.

use crate::theme;
use crate::ui::editor::WorkspaceMode;
use crate::ui::RightTab;
use egui::{Align, Color32, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, Ui, Vec2};
use harness_core::config::ThemeChoice;

/// Primary navigation destinations hosted on the Left Activity Rail.
/// Track 4 (`Cron`, `Channels`) extends this enum cleanly below the divider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailDestination {
    Chats,
    Code,
    Plan,
    Agents,
    Plugins,
    Memory,
    Skills,
    Cron,
    Channels,
    Images,
}

/// Actions emitted by the Left Activity Rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailAction {
    ToggleSidebar,
    Select(RailDestination),
    ToggleSettings,
    SelectTheme(ThemeChoice),
}

pub struct RailState<'a> {
    pub logo: Option<&'a egui::TextureHandle>,
    pub working: bool,
    pub sidebar_open: bool,
    pub in_settings: bool,
    pub in_memory: bool,
    pub in_skills: bool,
    pub in_cron: bool,
    pub in_channels: bool,
    pub in_images: bool,
    pub workspace_mode: WorkspaceMode,
    pub right_panel: bool,
    pub right_tab: RightTab,
    pub kanban_open: bool,
    pub active_agents: usize,
    pub pinned_skills_count: usize,
    pub active_crons_count: usize,
    pub configured_channels_count: usize,
    pub plugin_ok: bool,
    pub theme: ThemeChoice,
}

pub fn show(ui: &mut Ui, state: &RailState<'_>) -> Option<RailAction> {
    let mut action = None;

    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(6.0);

        // ── Top Anchor: Aura Circle Medallion (+ orbital pulse when working) ──
        let (med_rect, med_resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
        let med_resp = med_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if state.sidebar_open {
                "Aura Harness · Click to hide conversations sidebar (Ctrl+\\)"
            } else {
                "Aura Harness · Click to show conversations sidebar (Ctrl+\\)"
            });
        if ui.is_rect_visible(med_rect) {
            if med_resp.hovered() {
                ui.painter().circle_stroke(
                    med_rect.center(),
                    18.0,
                    Stroke::new(1.2_f32, theme::accent().gamma_multiply(0.55)),
                );
            }
            theme::paint_aura_medallion(ui, med_rect.shrink(1.0), state.logo, state.working);
        }
        if med_resp.clicked() {
            action = Some(RailAction::ToggleSidebar);
        }

        ui.add_space(4.0);
        paint_hairline(ui, 24.0);
        ui.add_space(2.0);

        // ── Primary Navigation Stack ──────────────────────────────────────────
        let in_chat_view = !state.in_settings
            && !state.in_memory
            && !state.in_skills
            && !state.in_cron
            && !state.in_channels
            && !state.in_images;
        let chats_active = in_chat_view && state.workspace_mode == WorkspaceMode::Chat;
        if rail_icon_button(
            ui,
            "rail-chats",
            chats_active,
            None,
            "Conversations & Chat · Ctrl+\\",
            paint_chat_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Chats));
        }

        let code_active = in_chat_view && state.workspace_mode.has_editor();
        if rail_icon_button(
            ui,
            "rail-code",
            code_active,
            None,
            "Code & Split Editor · Ctrl+E",
            paint_code_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Code));
        }

        let plan_active = in_chat_view && state.workspace_mode.is_plan();
        if rail_icon_button(
            ui,
            "rail-plan",
            plan_active,
            None,
            "Plan Studio · Ctrl+L",
            paint_plan_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Plan));
        }

        let agents_active =
            state.kanban_open || (state.right_panel && state.right_tab == RightTab::Members);
        let agents_dot = if state.active_agents > 0 {
            Some(theme::accent())
        } else {
            None
        };
        if rail_icon_button(
            ui,
            "rail-agents",
            agents_active,
            agents_dot,
            "Agents Crew & Kanban Board · Ctrl+K",
            paint_agents_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Agents));
        }

        let plugins_active = state.right_panel && state.right_tab == RightTab::Plugins;
        let plugins_dot = if !state.plugin_ok {
            Some(theme::warn())
        } else {
            None
        };
        if rail_icon_button(
            ui,
            "rail-plugins",
            plugins_active,
            plugins_dot,
            "MCP Patchbay & Plugins",
            paint_plugins_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Plugins));
        }

        ui.add_space(2.0);
        paint_hairline(ui, 20.0);
        ui.add_space(2.0);

        if rail_icon_button(
            ui,
            "rail-memory",
            state.in_memory,
            None,
            "Memory & AURA.md Studio (Unlimited AGENTMEM / Mnemai)",
            paint_memory_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Memory));
        }

        let skills_dot = if state.pinned_skills_count > 0 {
            Some(theme::quad_colors()[1])
        } else {
            None
        };
        if rail_icon_button(
            ui,
            "rail-skills",
            state.in_skills,
            skills_dot,
            "Reusable Skills Studio (~/.agents, ~/.aura, Project, Hermes)",
            paint_skills_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Skills));
        }

        let cron_dot = if state.active_crons_count > 0 {
            Some(theme::ok())
        } else {
            None
        };
        if rail_icon_button(
            ui,
            "rail-cron",
            state.in_cron,
            cron_dot,
            "Automations & Cron Studio (Shell + AI Prompt schedules)",
            paint_cron_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Cron));
        }

        let chan_dot = if state.configured_channels_count > 0 {
            Some(theme::quad_colors()[0])
        } else {
            None
        };
        if rail_icon_button(
            ui,
            "rail-channels",
            state.in_channels,
            chan_dot,
            "Unified Channels Hub (Telegram, Mattermost, WhatsApp, Email, Webhooks)",
            paint_channels_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Channels));
        }

        if rail_icon_button(
            ui,
            "rail-images",
            state.in_images,
            None,
            "Image Generation & Editing Studio (Local SDXS-512, Gemini, OpenAI)",
            paint_images_icon,
        )
        .clicked()
        {
            action = Some(RailAction::Select(RailDestination::Images));
        }
    });

    // ── Bottom Utility Stack: Settings + Theme Swatch Popover ─────────────────
    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(6.0);

        if rail_icon_button(
            ui,
            "rail-settings",
            state.in_settings,
            None,
            "Workspace Settings · Ctrl+,",
            paint_settings_icon,
        )
        .clicked()
        {
            action = Some(RailAction::ToggleSettings);
        }

        // Quick Theme Swatch Popover
        let swatch_id = ui.make_persistent_id("rail-theme-popover");
        let (sw_rect, sw_resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
        let sw_resp = sw_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Theme: {} · Click to switch Studio world", state.theme.label()));
        if ui.is_rect_visible(sw_rect) {
            let popup_open = ui.memory(|m| m.is_popup_open(swatch_id));
            if sw_resp.hovered() || popup_open {
                ui.painter()
                    .rect_filled(sw_rect, Rounding::same(8.0), theme::card_elevated());
                ui.painter().rect_stroke(
                    sw_rect,
                    Rounding::same(8.0),
                    Stroke::new(1.0_f32, theme::border_strong()),
                );
            }
            let p = theme::palette_for(state.theme);
            let c = sw_rect.center();
            ui.painter().circle_filled(c, 9.0, p.bg);
            ui.painter().circle_filled(c, 5.0, p.accent);
            ui.painter()
                .circle_stroke(c, 9.0, Stroke::new(1.2_f32, theme::border_strong()));
        }
        if sw_resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(swatch_id));
        }

        egui::popup::popup_above_or_below_widget(
            ui,
            swatch_id,
            &sw_resp,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(220.0);
                ui.set_max_width(240.0);
                ui.label(
                    RichText::new("AURA STUDIO THEMES")
                        .color(theme::faint())
                        .strong()
                        .size(10.5),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for choice in ThemeChoice::studio_themes() {
                            if theme_popover_row(ui, choice, choice == state.theme) {
                                action = Some(RailAction::SelectTheme(choice));
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("CLASSIC / LEGACY")
                                .color(theme::faint())
                                .strong()
                                .size(10.0),
                        );
                        ui.add_space(2.0);
                        for choice in ThemeChoice::legacy_themes() {
                            if theme_popover_row(ui, choice, choice == state.theme) {
                                action = Some(RailAction::SelectTheme(choice));
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }
                    });
            },
        );

        paint_hairline(ui, 24.0);
    });

    action
}

fn theme_popover_row(ui: &mut Ui, choice: ThemeChoice, selected: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(choice.hint());
    if ui.is_rect_visible(rect) {
        if selected || resp.hovered() {
            let fill = if selected {
                theme::accent_soft()
            } else {
                theme::card_elevated()
            };
            ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
        }
        let pal = theme::palette_for(choice);
        let sw = Rect::from_center_size(Pos2::new(rect.left() + 14.0, rect.center().y), Vec2::splat(13.0));
        ui.painter().rect_filled(sw, Rounding::same(3.5), pal.bg);
        ui.painter().circle_filled(sw.center(), 3.4, pal.accent);
        ui.painter()
            .rect_stroke(sw, Rounding::same(3.5), Stroke::new(1.0_f32, theme::border_strong()));
        ui.painter().text(
            Pos2::new(rect.left() + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            choice.label(),
            egui::FontId::proportional(12.2),
            if selected { theme::accent() } else { theme::text() },
        );
        if !choice.is_dark() {
            ui.painter().text(
                Pos2::new(rect.right() - 8.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                "light",
                egui::FontId::proportional(10.0),
                theme::dim(),
            );
        }
    }
    resp.clicked()
}

fn paint_hairline(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::ZERO, theme::border_subtle());
}

fn rail_icon_button(
    ui: &mut Ui,
    salt: &str,
    active: bool,
    dot: Option<Color32>,
    tooltip: &str,
    draw_icon: fn(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let press_t = ui.ctx().animate_bool_with_time(
            egui::Id::new(salt).with("press"),
            resp.is_pointer_button_down_on(),
            0.08,
        );
        let draw_rect = rect.shrink(1.2 * press_t);
        if active {
            ui.painter()
                .rect_filled(draw_rect, Rounding::same(8.0), theme::accent_soft());
            ui.painter().rect_stroke(
                draw_rect,
                Rounding::same(8.0),
                Stroke::new(1.0_f32, theme::badge_stroke(theme::accent())),
            );
            let bar = Rect::from_min_max(
                Pos2::new(rect.left() - 4.0, rect.top() + 8.0),
                Pos2::new(rect.left() - 1.5, rect.bottom() - 8.0),
            );
            ui.painter()
                .rect_filled(bar, Rounding::same(1.5), theme::accent());
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(draw_rect, Rounding::same(8.0), theme::card_elevated());
        }

        let fg = if active {
            theme::accent()
        } else if resp.hovered() {
            theme::text()
        } else {
            theme::text_secondary()
        };
        let icon_rect = Rect::from_center_size(draw_rect.center(), Vec2::splat(16.0));
        draw_icon(ui.painter(), icon_rect, fg);

        if let Some(d_col) = dot {
            ui.painter().circle_filled(
                Pos2::new(draw_rect.right() - 6.0, draw_rect.top() + 6.0),
                3.2,
                d_col,
            );
        }
    }
    resp
}

fn paint_chat_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.5_f32, col);
    let body = Rect::from_min_max(
        Pos2::new(r.left() + 1.0, r.top() + 1.5),
        Pos2::new(r.right() - 1.0, r.bottom() - 3.5),
    );
    p.rect_stroke(body, Rounding::same(3.0), stroke);
    p.line_segment(
        [
            Pos2::new(body.left() + 3.5, body.bottom()),
            Pos2::new(body.left() + 2.5, r.bottom() - 0.5),
        ],
        stroke,
    );
    p.line_segment(
        [
            Pos2::new(body.left() + 2.5, r.bottom() - 0.5),
            Pos2::new(body.left() + 6.5, body.bottom()),
        ],
        stroke,
    );
}

fn paint_code_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.55_f32, col);
    let cy = r.center().y;
    // Left chevron `<`
    p.line_segment([Pos2::new(r.left() + 5.0, r.top() + 3.5), Pos2::new(r.left() + 1.0, cy)], stroke);
    p.line_segment([Pos2::new(r.left() + 1.0, cy), Pos2::new(r.left() + 5.0, r.bottom() - 3.5)], stroke);
    // Right chevron `>`
    p.line_segment([Pos2::new(r.right() - 5.0, r.top() + 3.5), Pos2::new(r.right() - 1.0, cy)], stroke);
    p.line_segment([Pos2::new(r.right() - 1.0, cy), Pos2::new(r.right() - 5.0, r.bottom() - 3.5)], stroke);
    // Center slash `/`
    p.line_segment(
        [Pos2::new(r.center().x + 1.5, r.top() + 2.0), Pos2::new(r.center().x - 1.5, r.bottom() - 2.0)],
        stroke,
    );
}

fn paint_plan_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.4_f32, col);
    let a = Pos2::new(r.left() + 3.5, r.top() + 3.5);
    let b = Pos2::new(r.right() - 3.5, r.center().y);
    let c = Pos2::new(r.left() + 3.5, r.bottom() - 3.5);
    p.line_segment([a, b], stroke);
    p.line_segment([c, b], stroke);
    for pt in [a, b, c] {
        p.circle_filled(pt, 2.3, col);
    }
}

fn paint_agents_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.4_f32, col);
    let c = r.center();
    p.circle_stroke(c, r.width() * 0.38, stroke);
    p.circle_filled(Pos2::new(c.x, r.top() + 2.0), 2.0, col);
    p.circle_filled(Pos2::new(r.right() - 2.0, r.bottom() - 3.5), 2.0, col);
    p.circle_filled(Pos2::new(r.left() + 2.0, r.bottom() - 3.5), 2.0, col);
}

fn paint_plugins_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let s = 5.2;
    let gap = 2.6;
    let x0 = r.center().x - s - gap * 0.5;
    let y0 = r.center().y - s - gap * 0.5;
    let stroke = Stroke::new(1.3_f32, col);
    for dx in [0.0, s + gap] {
        for dy in [0.0, s + gap] {
            let cell = Rect::from_min_size(Pos2::new(x0 + dx, y0 + dy), Vec2::splat(s));
            p.rect_stroke(cell, Rounding::same(1.5), stroke);
        }
    }
}

fn paint_memory_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let c = r.center();
    let stroke = Stroke::new(1.35_f32, col);
    // Concentric Mnemai orbital core
    p.circle_stroke(c, r.width() * 0.44, stroke);
    p.circle_stroke(c, r.width() * 0.24, Stroke::new(1.1_f32, col.gamma_multiply(0.75)));
    p.circle_filled(c, 2.1, col);
}

fn paint_skills_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.35_f32, col);
    let cx = r.center().x;
    // Layered diamond/cards stack representing reusable skills
    let top = [
        Pos2::new(cx, r.top() + 1.5),
        Pos2::new(r.right() - 1.5, r.top() + 6.0),
        Pos2::new(cx, r.top() + 10.5),
        Pos2::new(r.left() + 1.5, r.top() + 6.0),
    ];
    for i in 0..4 {
        p.line_segment([top[i], top[(i + 1) % 4]], stroke);
    }
    p.line_segment(
        [Pos2::new(r.left() + 2.0, r.bottom() - 4.5), Pos2::new(cx, r.bottom() - 0.8)],
        stroke,
    );
    p.line_segment(
        [Pos2::new(cx, r.bottom() - 0.8), Pos2::new(r.right() - 2.0, r.bottom() - 4.5)],
        stroke,
    );
}

fn paint_cron_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let c = r.center();
    let rad = r.width() * 0.43;
    let stroke = Stroke::new(1.35_f32, col);
    p.circle_stroke(c, rad, stroke);
    p.line_segment([c, Pos2::new(c.x, c.y - rad * 0.58)], stroke);
    p.line_segment([c, Pos2::new(c.x + rad * 0.48, c.y + rad * 0.22)], stroke);
    p.circle_filled(c, 1.4, col);
}

fn paint_channels_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let c = r.center();
    let stroke = Stroke::new(1.35_f32, col);
    // Broadcast node + radiating rings
    p.circle_filled(c, 2.3, col);
    for (rad, alpha) in [(r.width() * 0.27, 0.85_f32), (r.width() * 0.44, 0.55_f32)] {
        let s = Stroke::new(1.25_f32, col.gamma_multiply(alpha));
        // Left & right broadcast arcs using short segments
        for side in [-1.0_f32, 1.0_f32] {
            let mut pts = Vec::with_capacity(7);
            for i in 0..=6 {
                let t = -0.85 + (i as f32 / 6.0) * 1.7;
                let a = if side > 0.0 { t } else { std::f32::consts::PI + t };
                pts.push(Pos2::new(c.x + rad * a.cos(), c.y + rad * a.sin()));
            }
            p.add(egui::Shape::line(pts, s));
        }
    }
    let _ = stroke;
}

fn paint_images_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.35_f32, col);
    let frame = r.shrink(1.5);
    p.rect_stroke(frame, Rounding::same(2.5), stroke);
    p.circle_filled(
        Pos2::new(frame.left() + frame.width() * 0.30, frame.top() + frame.height() * 0.32),
        1.7,
        col,
    );
    let pts = vec![
        Pos2::new(frame.left() + 1.5, frame.bottom() - 2.0),
        Pos2::new(frame.left() + frame.width() * 0.44, frame.center().y + 1.0),
        Pos2::new(frame.left() + frame.width() * 0.62, frame.center().y + 3.2),
        Pos2::new(frame.left() + frame.width() * 0.78, frame.center().y - 1.2),
        Pos2::new(frame.right() - 1.5, frame.bottom() - 2.0),
    ];
    p.add(egui::Shape::line(pts, stroke));
}

fn paint_settings_icon(p: &egui::Painter, r: Rect, col: Color32) {
    let stroke = Stroke::new(1.4_f32, col);
    let y1 = r.top() + 4.0;
    let y2 = r.center().y;
    let y3 = r.bottom() - 4.0;
    p.line_segment([Pos2::new(r.left() + 1.0, y1), Pos2::new(r.right() - 1.0, y1)], stroke);
    p.line_segment([Pos2::new(r.left() + 1.0, y2), Pos2::new(r.right() - 1.0, y2)], stroke);
    p.line_segment([Pos2::new(r.left() + 1.0, y3), Pos2::new(r.right() - 1.0, y3)], stroke);
    p.circle_filled(Pos2::new(r.left() + 5.0, y1), 2.2, col);
    p.circle_filled(Pos2::new(r.right() - 5.0, y2), 2.2, col);
    p.circle_filled(Pos2::new(r.center().x, y3), 2.2, col);
}
