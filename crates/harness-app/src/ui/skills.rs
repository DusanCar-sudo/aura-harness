//! Reusable Skills Studio: cross-agent `SKILL.md` browser & editor across
//! `~/.agents/skills`, `~/.aura/skills`, `<project>/.agents/skills`, and `~/.hermes/skills`,
//! with Pin-to-Prompt toggles and 1-click "Package Current Chat as Skill".

use crate::theme;
use egui::{Align, Layout, RichText, Rounding, Sense, Stroke, Ui, Vec2};
use harness_core::skills::{self, SkillEntry, SkillScope};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillMode {
    Auto,
    Pin,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillsAction {
    SetMode(String, SkillMode),
    SaveSkill {
        name: String,
        description: String,
        body: String,
    },
    PackageCurrentChat,
    UseInChat(String),
    Refresh,
}

pub struct SkillsStudioState {
    pub skills: Vec<SkillEntry>,
    pub query: String,
    pub scope_filter: String,
    pub selected_id: Option<String>,
    pub creating_new: bool,
    pub draft_name: String,
    pub draft_description: String,
    pub draft_body: String,
    pub banner: Option<(String, bool)>,
}

impl Default for SkillsStudioState {
    fn default() -> Self {
        Self {
            skills: Vec::new(),
            query: String::new(),
            scope_filter: "all".to_string(),
            selected_id: None,
            creating_new: false,
            draft_name: String::new(),
            draft_description: String::new(),
            draft_body: String::new(),
            banner: None,
        }
    }
}

impl SkillsStudioState {
    pub fn reload(&mut self, project_root: Option<&Path>) {
        self.skills = skills::discover_skills(project_root);
        if !self.creating_new {
            if let Some(ref id) = self.selected_id {
                if let Some(found) = self.skills.iter().find(|s| s.id == *id).cloned() {
                    self.load_draft(&found);
                } else {
                    self.selected_id = None;
                }
            }
            if self.selected_id.is_none() {
                if let Some(first) = self.skills.first().cloned() {
                    self.selected_id = Some(first.id.clone());
                    self.load_draft(&first);
                }
            }
        }
    }

    pub fn select_skill(&mut self, skill: &SkillEntry) {
        self.creating_new = false;
        self.selected_id = Some(skill.id.clone());
        self.load_draft(skill);
        self.banner = None;
    }

    pub fn start_new_skill(&mut self, name: String, description: String, body: String) {
        self.creating_new = true;
        self.selected_id = None;
        self.draft_name = name;
        self.draft_description = description;
        self.draft_body = body;
        self.banner = None;
    }

    fn load_draft(&mut self, skill: &SkillEntry) {
        self.draft_name = skill.name.clone();
        self.draft_description = skill.description.clone();
        self.draft_body = skill.body.clone();
    }
}

pub fn show(
    ui: &mut Ui,
    state: &mut SkillsStudioState,
    pinned_ids: &[String],
    disabled_ids: &[String],
    has_active_chat: bool,
) -> Option<SkillsAction> {
    let mut action = None;
    let avail_w = ui.available_width();
    let list_w = (avail_w * 0.33).clamp(230.0, 320.0);

    egui::SidePanel::left("skills-list-col")
        .resizable(true)
        .default_width(list_w)
        .width_range(210.0..=380.0)
        .frame(
            egui::Frame::none()
                .fill(theme::panel())
                .inner_margin(egui::Margin::same(12.0)),
        )
        .show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("SKILLS STUDIO")
                        .color(theme::faint())
                        .strong()
                        .size(10.5),
                );
                crate::ui::pill_badge(
                    ui,
                    &format!("{} skills", state.skills.len()),
                    theme::quad_colors()[1],
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::ui::ghost_button(ui, "↻")
                        .on_hover_text("Rescan ~/.agents, ~/.aura, Project, and ~/.hermes skills")
                        .clicked()
                    {
                        action = Some(SkillsAction::Refresh);
                    }
                });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if crate::ui::primary_button(ui, "+  New skill", true).clicked() {
                    state.start_new_skill(
                        String::new(),
                        String::new(),
                        "# Workflow\n\n## Steps\n1. ".to_string(),
                    );
                }
                if crate::ui::clickable_pill(
                    ui,
                    "Package chat",
                    theme::quad_colors()[3],
                    false,
                )
                .on_hover_text(if has_active_chat {
                    "Extract a reusable SKILL.md draft from the current chat session"
                } else {
                    "Start or open a chat first to package it as a reusable skill"
                })
                .clicked()
                {
                    action = Some(SkillsAction::PackageCurrentChat);
                }
            });
            ui.add_space(6.0);

            // Search box
            egui::Frame::none()
                .fill(theme::field())
                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    let row_w = ui.available_width().max(60.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(row_w, 20.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if !state.query.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("✕").color(theme::dim()).size(10.5),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                            {
                                state.query.clear();
                            }
                            let w = ui.available_width().max(40.0);
                            crate::ui::text_edit(
                                ui,
                                &mut state.query,
                                crate::ui::TextEditSpec::singleline()
                                    .hint("Filter skills…")
                                    .frame(false)
                                    .width(w),
                            );
                        },
                    );
                });
            ui.add_space(6.0);

            // Scope filter pills
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for (id, lbl) in [
                    ("all", "All"),
                    ("pinned", "Pinned"),
                    ("agents", "Agents"),
                    ("aura", "Aura"),
                    ("project", "Project"),
                    ("hermes", "Hermes"),
                ] {
                    let active = state.scope_filter == id;
                    if crate::ui::clickable_pill(ui, lbl, theme::text_secondary(), active).clicked()
                    {
                        state.scope_filter = id.to_string();
                    }
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<SkillEntry> = state
                .skills
                .iter()
                .filter(|s| {
                    let is_pinned = pinned_ids.iter().any(|p| p == &s.id);
                    let scope_ok = match state.scope_filter.as_str() {
                        "pinned" => is_pinned,
                        "agents" => s.scope == SkillScope::Agents,
                        "aura" => s.scope == SkillScope::Aura,
                        "project" => s.scope == SkillScope::Project,
                        "hermes" => s.scope == SkillScope::Hermes,
                        _ => true,
                    };
                    if !scope_ok {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    s.name.to_ascii_lowercase().contains(&q)
                        || s.description.to_ascii_lowercase().contains(&q)
                        || s.id.contains(&q)
                })
                .cloned()
                .collect();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    if filtered.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("No matching skills found.")
                                .color(theme::faint())
                                .italics()
                                .small(),
                        );
                    }
                    for skill in &filtered {
                        let selected = !state.creating_new
                            && state.selected_id.as_deref() == Some(skill.id.as_str());
                        let is_pinned = pinned_ids.iter().any(|p| p == &skill.id);
                        let is_disabled = disabled_ids.iter().any(|d| d == &skill.id);
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 46.0),
                            Sense::click(),
                        );
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if ui.is_rect_visible(rect) {
                            let fill = if selected {
                                theme::accent_soft()
                            } else if resp.hovered() {
                                theme::card_elevated()
                            } else {
                                theme::card()
                            };
                            ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
                            if selected {
                                let bar = egui::Rect::from_min_max(
                                    egui::pos2(rect.left() + 1.5, rect.top() + 7.0),
                                    egui::pos2(rect.left() + 4.0, rect.bottom() - 7.0),
                                );
                                ui.painter()
                                    .rect_filled(bar, Rounding::same(1.5), theme::accent());
                            }
                            // Right scope pill
                            let scope_col = match skill.scope {
                                SkillScope::Project => theme::quad_colors()[0],
                                SkillScope::Agents => theme::quad_colors()[1],
                                SkillScope::Aura => theme::quad_colors()[2],
                                SkillScope::Hermes => theme::quad_colors()[3],
                            };
                            let badge_txt = if is_pinned {
                                format!("★ {}", skill.scope.label())
                            } else {
                                skill.scope.label().to_string()
                            };
                            let bg_gal = ui.painter().layout_no_wrap(
                                badge_txt,
                                egui::FontId::monospace(9.5),
                                scope_col,
                            );
                            let bw = bg_gal.size().x + 10.0;
                            let bh = bg_gal.size().y + 3.0;
                            let br = egui::Rect::from_min_size(
                                egui::pos2(rect.right() - bw - 8.0, rect.top() + 8.0),
                                Vec2::new(bw, bh),
                            );
                            ui.painter()
                                .rect_filled(br, Rounding::same(4.0), theme::badge_fill(scope_col));
                            ui.painter().galley(
                                egui::pos2(
                                    br.center().x - bg_gal.size().x * 0.5,
                                    br.center().y - bg_gal.size().y * 0.5,
                                ),
                                bg_gal,
                                scope_col,
                            );

                            let name_clip = egui::Rect::from_min_max(
                                egui::pos2(rect.left() + 10.0, rect.top()),
                                egui::pos2((br.left() - 6.0).max(rect.left() + 30.0), rect.top() + 26.0),
                            );
                            let title_col = if is_disabled {
                                theme::faint()
                            } else if selected {
                                theme::accent()
                            } else {
                                theme::text()
                            };
                            ui.painter().with_clip_rect(name_clip).text(
                                egui::pos2(rect.left() + 10.0, rect.top() + 15.0),
                                egui::Align2::LEFT_CENTER,
                                &skill.name,
                                egui::FontId::proportional(12.3),
                                title_col,
                            );
                            let desc_clip = egui::Rect::from_min_max(
                                egui::pos2(rect.left() + 10.0, rect.top() + 24.0),
                                egui::pos2(rect.right() - 8.0, rect.bottom()),
                            );
                            let desc_txt = if skill.description.trim().is_empty() {
                                skill.path.display().to_string()
                            } else {
                                skill.description.clone()
                            };
                            ui.painter().with_clip_rect(desc_clip).text(
                                egui::pos2(rect.left() + 10.0, rect.top() + 33.0),
                                egui::Align2::LEFT_CENTER,
                                desc_txt,
                                egui::FontId::proportional(10.5),
                                theme::dim(),
                            );
                        }
                        if resp.clicked() {
                            state.select_skill(skill);
                        }
                    }
                });
        });

    // Right pane: SKILL.md Inspector & Editor
    egui::Frame::none()
        .fill(theme::bg())
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            if let Some((msg, is_err)) = state.banner.clone() {
                let col = if is_err { theme::danger() } else { theme::ok() };
                egui::Frame::none()
                    .fill(theme::badge_fill(col))
                    .stroke(Stroke::new(1.0_f32, theme::badge_stroke(col)))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&msg).color(col).size(11.8));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if crate::ui::ghost_button(ui, "✕").clicked() {
                                    state.banner = None;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }

            let active_skill = if state.creating_new {
                None
            } else {
                state
                    .selected_id
                    .as_deref()
                    .and_then(|id| state.skills.iter().find(|s| s.id == id))
                    .cloned()
            };

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if state.creating_new {
                        "New Reusable Skill"
                    } else if let Some(ref s) = active_skill {
                        s.name.as_str()
                    } else {
                        "Select or Create a Skill"
                    })
                    .color(theme::text())
                    .strong()
                    .size(17.5),
                );
                if let Some(ref s) = active_skill {
                    crate::ui::pill_badge(ui, s.scope.label(), theme::quad_colors()[1]);
                }
            });
            if let Some(ref s) = active_skill {
                ui.add(
                    egui::Label::new(
                        RichText::new(s.path.display().to_string())
                            .color(theme::dim())
                            .monospace()
                            .size(10.8),
                    )
                    .truncate(),
                );
            } else {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Saves as standard cross-agent SKILL.md under {}",
                            skills::primary_skills_dir().display()
                        ))
                        .color(theme::dim())
                        .size(11.3),
                    )
                    .wrap(),
                );
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let can_save = !state.draft_name.trim().is_empty()
                    && !state.draft_body.trim().is_empty();
                if crate::ui::primary_button(ui, "Save SKILL.md", can_save).clicked() {
                    action = Some(SkillsAction::SaveSkill {
                        name: state.draft_name.clone(),
                        description: state.draft_description.clone(),
                        body: state.draft_body.clone(),
                    });
                }
                if let Some(ref s) = active_skill {
                    let is_pinned = pinned_ids.iter().any(|p| p == &s.id);
                    let is_disabled = disabled_ids.iter().any(|d| d == &s.id);
                    let mut mode = if is_disabled {
                        SkillMode::Off
                    } else if is_pinned {
                        SkillMode::Pin
                    } else {
                        SkillMode::Auto
                    };
                    if crate::ui::segmented_tabs(ui, &mut mode, &[
                        (SkillMode::Auto, "Auto"), (SkillMode::Pin, "Pin"), (SkillMode::Off, "Off"),
                    ]) {
                        action = Some(SkillsAction::SetMode(s.id.clone(), mode));
                    }
                    if crate::ui::ghost_button(ui, "Use in chat").clicked() {
                        action = Some(SkillsAction::UseInChat(format!(
                            "Apply the `{}` skill ({}):\n",
                            s.name,
                            s.path.display()
                        )));
                    }
                }
            });
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Name").color(theme::dim()).small());
                let name_w = (ui.available_width() - 4.0).clamp(120.0, 220.0);
                crate::ui::text_edit(
                    ui,
                    &mut state.draft_name,
                    crate::ui::TextEditSpec::singleline()
                        .width(name_w)
                        .hint("e.g. deploy-release-checklist"),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Description").color(theme::dim()).small());
                let w = ui.available_width().max(140.0);
                crate::ui::text_edit(
                    ui,
                    &mut state.draft_description,
                    crate::ui::TextEditSpec::singleline()
                        .width(w)
                        .hint("When the agent should activate this skill…"),
                );
            });
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    crate::ui::text_edit(
                        ui,
                        &mut state.draft_body,
                        crate::ui::TextEditSpec::multiline()
                            .code()
                            .rows(22)
                            .width(f32::INFINITY)
                            .hint("# Skill instructions, commands, and verification checklist…"),
                    );
                });
        });

    action
}
