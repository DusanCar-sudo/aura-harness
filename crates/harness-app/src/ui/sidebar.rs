//! Left sidebar: brand mark, conversation list, plugin status, settings entry.

use crate::theme;
use egui::{Align, Layout, RichText, Ui};
use harness_core::config::ThemeChoice;
use harness_core::session::SessionHeader;

/// What the user did in the sidebar this frame.
#[derive(Debug, Clone)]
pub enum SidebarAction {
    NewSession,
    Open(String),
    Delete(String),
    RenameRequest(String),
    OpenSettings,
    OpenPlugins,
    /// Switch theme from the sidebar picker.
    Theme(ThemeChoice),
}

pub struct SidebarState<'a> {
    pub sessions: &'a [SessionHeader],
    pub current_id: Option<&'a str>,
    /// Human-readable plugin/tool status, shown as a footer.
    pub plugin_status: &'a str,
    pub plugin_ok: bool,
    /// The Aura mark, loaded from the real artwork.
    pub mark: Option<&'a egui::TextureHandle>,
    pub theme: ThemeChoice,
}

pub fn show(ui: &mut Ui, state: &SidebarState<'_>) -> Option<SidebarAction> {
    let mut action = None;

    ui.add_space(4.0);
    // Compact brand lockup: rounded mark, crisp wordmark + HARNESS badge, hairline stripes.
    ui.horizontal(|ui| {
        let size = egui::vec2(32.0, 32.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        match state.mark {
            Some(tex) => {
                ui.painter().rect_filled(rect, 7.0, theme::card());
                ui.painter().image(
                    tex.id(),
                    rect.shrink(1.0),
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    rect,
                    7.0,
                    egui::Stroke::new(1.0_f32, theme::border_subtle()),
                );
            }
            None => {
                theme::stripes(ui, size.x);
            }
        }
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("AURA")
                        .color(theme::text())
                        .strong()
                        .size(17.0),
                );
                crate::ui::pill_badge(ui, "HARNESS", theme::accent());
            });
            ui.label(
                RichText::new("autonomous workstation")
                    .color(theme::dim())
                    .size(10.5),
            );
        });
    });
    ui.add_space(6.0);
    theme::stripes_height(ui, ui.available_width(), 2.0);
    ui.add_space(10.0);

    // Full-width primary New Chat trigger with keyboard shortcut hint.
    {
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Start a fresh conversation · Ctrl+N");
        if ui.is_rect_visible(rect) {
            let fill = if resp.hovered() {
                theme::bubble()
            } else {
                theme::card()
            };
            let stroke = if resp.hovered() {
                theme::accent()
            } else {
                theme::badge_stroke(theme::accent())
            };
            ui.painter()
                .rect_filled(rect, egui::Rounding::same(7.0), fill);
            ui.painter().rect_stroke(
                rect,
                egui::Rounding::same(7.0),
                egui::Stroke::new(1.0_f32, stroke),
            );
            ui.painter().text(
                rect.left_center() + egui::vec2(11.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "+",
                egui::FontId::proportional(14.0),
                theme::accent(),
            );
            ui.painter().text(
                rect.left_center() + egui::vec2(25.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "New chat",
                egui::FontId::proportional(12.8),
                theme::text(),
            );
            ui.painter().text(
                rect.right_center() - egui::vec2(10.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                "Ctrl+N",
                egui::FontId::monospace(10.5),
                theme::dim(),
            );
        }
        if resp.clicked() {
            action = Some(SidebarAction::NewSession);
        }
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("CONVERSATIONS")
                .color(theme::faint())
                .strong()
                .size(10.5),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}", state.sessions.len()))
                    .color(theme::faint())
                    .monospace()
                    .size(10.5),
            );
        });
    });
    ui.add_space(2.0);

    // Pin the footer BEFORE the scroll area so a long session list can never
    // overlap Settings, Theme, or the plugin status strip.
    let mut pick = state.theme;
    let footer_frame = egui::Frame::none()
        .fill(theme::palette_for(state.theme).panel)
        .inner_margin(egui::Margin {
            left: 0.0,
            right: 0.0,
            top: 8.0,
            bottom: 6.0,
        });
    egui::TopBottomPanel::bottom("sidebar-footer")
        .show_separator_line(true)
        .frame(footer_frame)
        .show_inside(ui, |ui| {
            // Clickable MCP / tools health bar.
            let dot_color = if state.plugin_ok {
                theme::ok()
            } else {
                theme::warn()
            };
            let status_w = ui.available_width();
            let (s_rect, s_resp) =
                ui.allocate_exact_size(egui::vec2(status_w, 24.0), egui::Sense::click());
            let s_resp = s_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open Plugins & MCP servers");
            if ui.is_rect_visible(s_rect) {
                if s_resp.hovered() {
                    ui.painter()
                        .rect_filled(s_rect, egui::Rounding::same(5.0), theme::card());
                }
                ui.painter().circle_filled(
                    egui::pos2(s_rect.left() + 8.0, s_rect.center().y),
                    3.5,
                    dot_color,
                );
                let clip = egui::Rect::from_min_max(
                    egui::pos2(s_rect.left() + 18.0, s_rect.top()),
                    egui::pos2(s_rect.right() - 4.0, s_rect.bottom()),
                );
                ui.painter().with_clip_rect(clip).text(
                    egui::pos2(s_rect.left() + 18.0, s_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    state.plugin_status,
                    egui::FontId::proportional(11.5),
                    if s_resp.hovered() {
                        theme::text()
                    } else {
                        theme::dim()
                    },
                );
            }
            if s_resp.clicked() {
                action = Some(SidebarAction::OpenPlugins);
            }

            ui.add_space(6.0);
            ui.spacing_mut().interact_size.y = 28.0;
            let half = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(76.0);
            ui.horizontal(|ui| {
                let settings_btn = egui::Button::new(
                    RichText::new("⚙  Settings")
                        .color(theme::text_secondary())
                        .size(12.0),
                )
                .fill(theme::card())
                .rounding(egui::Rounding::same(6.0))
                .min_size(egui::vec2(half, 28.0));
                if ui
                    .add(settings_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Settings · providers, keys, model, agents, plugins (Ctrl+,)")
                    .clicked()
                {
                    action = Some(SidebarAction::OpenSettings);
                }

                let current_label = match state.theme {
                    ThemeChoice::Nature => "Nature",
                    ThemeChoice::ChatGpt => "ChatGPT",
                    _ => state.theme.label(),
                };
                let palette = egui::ComboBox::from_id_salt("sidebar-theme")
                    .selected_text(
                        RichText::new(format!("● {current_label}"))
                            .color(theme::accent())
                            .size(12.0),
                    )
                    .width(half)
                    .show_ui(ui, |ui| {
                        ui.small(RichText::new("Dark themes").color(theme::dim()).strong());
                        for choice in ThemeChoice::all().into_iter().filter(|t| t.is_dark()) {
                            let pal = theme::palette_for(choice);
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(11.0, 11.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(rect, 3.0, pal.accent);
                                ui.selectable_value(&mut pick, choice, choice.label());
                            });
                        }
                        ui.separator();
                        ui.small(RichText::new("Light themes").color(theme::dim()).strong());
                        for choice in ThemeChoice::all().into_iter().filter(|t| !t.is_dark()) {
                            let pal = theme::palette_for(choice);
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(11.0, 11.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(rect, 3.0, pal.accent);
                                ui.selectable_value(&mut pick, choice, choice.label());
                            });
                        }
                    });
                palette
                    .response
                    .on_hover_text(format!("Theme · {}", state.theme.label()));
            });
        });

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if state.sessions.is_empty() {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No conversations yet.")
                        .color(theme::faint())
                        .italics()
                        .small(),
                );
            }
            for header in state.sessions {
                let selected = state.current_id == Some(header.id.as_str());
                if let Some(act) = session_row(ui, header, selected) {
                    action = Some(act);
                }
            }
        });

    if pick != state.theme {
        action = Some(SidebarAction::Theme(pick));
    }

    action
}

fn session_row(
    ui: &mut Ui,
    header: &SessionHeader,
    selected: bool,
) -> Option<SidebarAction> {
    let mut action = None;
    let width = ui.available_width();
    let height = 30.0;
    let id = ui.make_persistent_id(("session-row", header.id.as_str()));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());

    let pointer_in_row = ui.rect_contains_pointer(rect);
    let actions_w = if pointer_in_row { 46.0 } else { 0.0 };
    let main_rect = egui::Rect::from_min_max(
        rect.min,
        egui::pos2((rect.right() - actions_w).max(rect.left() + 24.0), rect.bottom()),
    );
    let main_resp = ui
        .interact(main_rect, id.with("open"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{}\nClick to open · double-click or right-click to rename",
            if header.title.trim().is_empty() {
                "(untitled)"
            } else {
                header.title.trim()
            }
        ));

    if ui.is_rect_visible(rect) {
        if selected || pointer_in_row {
            let fill = if selected {
                theme::accent_soft()
            } else {
                theme::card()
            };
            ui.painter()
                .rect_filled(rect, egui::Rounding::same(6.0), fill);
            if selected {
                let bar = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 1.5, rect.top() + 6.0),
                    egui::pos2(rect.left() + 4.0, rect.bottom() - 6.0),
                );
                ui.painter()
                    .rect_filled(bar, egui::Rounding::same(1.5), theme::accent());
            }
        }

        let title = if header.title.trim().is_empty() {
            "(untitled)"
        } else {
            header.title.trim()
        };
        let left_pad = if selected { 10.0 } else { 8.0 };
        let text_clip = egui::Rect::from_min_max(
            egui::pos2(rect.left() + left_pad, rect.top()),
            egui::pos2(
                (rect.right() - actions_w - 6.0).max(rect.left() + left_pad),
                rect.bottom(),
            ),
        );
        let text_col = if selected || pointer_in_row {
            theme::text()
        } else {
            theme::text_secondary()
        };
        ui.painter().with_clip_rect(text_clip).text(
            egui::pos2(rect.left() + left_pad, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(12.8),
            text_col,
        );
    }

    if pointer_in_row {
        let del_rect = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 24.0, rect.center().y - 10.0),
            egui::vec2(20.0, 20.0),
        );
        let ren_rect = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 45.0, rect.center().y - 10.0),
            egui::vec2(20.0, 20.0),
        );
        let ren_resp = ui
            .interact(ren_rect, id.with("ren"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Rename conversation");
        let del_resp = ui
            .interact(del_rect, id.with("del"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Delete conversation");

        if ui.is_rect_visible(rect) {
            if ren_resp.hovered() {
                ui.painter()
                    .rect_filled(ren_rect, egui::Rounding::same(4.0), theme::bubble());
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
                    egui::Rounding::same(4.0),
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

    #[test]
    fn shortens_long_titles() {
        assert_eq!(short_title("hi"), "hi");
        assert_eq!(short_title(""), "(untitled)");
        let long = "a".repeat(40);
        let out = short_title(&long);
        assert!(out.ends_with('…'));
        assert_eq!(out.chars().count(), 27);
    }
}
