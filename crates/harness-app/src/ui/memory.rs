//! Memory & Standing Rules Studio: unlimited plain-file AGENTMEM / Mnemai browser & editor
//! plus `~/AURA.md` standing rules. Zero character limits, secret-safe atomic saves.

use crate::theme;
use egui::{Align, Layout, RichText, Rounding, Sense, Stroke, Ui, Vec2};
use harness_core::memory::{self, MemoryNote};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryAction {
    SaveNote(MemoryNote),
    DeleteNote(String),
    SaveAuraMd(String),
    InsertInChat(String),
    Refresh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectedMemory {
    AuraMd,
    Note(String),
    NewDraft,
}

pub struct MemoryStudioState {
    pub store_dir: PathBuf,
    pub notes: Vec<MemoryNote>,
    pub aura_md: String,
    pub aura_md_dirty: bool,
    pub query: String,
    pub type_filter: String,
    selected: SelectedMemory,
    // Editable draft fields for the currently open note.
    pub draft_filename: String,
    pub draft_name: String,
    pub draft_description: String,
    pub draft_type: String,
    pub draft_source: String,
    pub draft_verified: bool,
    pub draft_body: String,
    pub banner: Option<(String, bool)>,
}

impl Default for MemoryStudioState {
    fn default() -> Self {
        Self {
            store_dir: memory::store_dir(),
            notes: Vec::new(),
            aura_md: String::new(),
            aura_md_dirty: false,
            query: String::new(),
            type_filter: "all".to_string(),
            selected: SelectedMemory::AuraMd,
            draft_filename: String::new(),
            draft_name: String::new(),
            draft_description: String::new(),
            draft_type: "project".to_string(),
            draft_source: "observed".to_string(),
            draft_verified: true,
            draft_body: String::new(),
            banner: None,
        }
    }
}

impl MemoryStudioState {
    pub fn reload(&mut self) {
        self.store_dir = memory::store_dir();
        self.notes = memory::list_notes(&self.store_dir).unwrap_or_default();
        self.aura_md = memory::load_aura_md();
        self.aura_md_dirty = false;
        if let SelectedMemory::Note(ref fname) = self.selected {
            if let Some(found) = self.notes.iter().find(|n| n.filename == *fname).cloned() {
                self.load_draft(&found);
            } else {
                self.selected = SelectedMemory::AuraMd;
            }
        }
    }

    pub fn select_note(&mut self, note: &MemoryNote) {
        self.selected = SelectedMemory::Note(note.filename.clone());
        self.load_draft(note);
        self.banner = None;
    }

    pub fn start_new_note(&mut self) {
        self.selected = SelectedMemory::NewDraft;
        self.draft_filename.clear();
        self.draft_name = String::new();
        self.draft_description = String::new();
        self.draft_type = "project".to_string();
        self.draft_source = "observed".to_string();
        self.draft_verified = true;
        self.draft_body = String::new();
        self.banner = None;
    }

    fn load_draft(&mut self, note: &MemoryNote) {
        self.draft_filename = note.filename.clone();
        self.draft_name = note.name.clone();
        self.draft_description = note.description.clone();
        self.draft_type = note.note_type.clone();
        self.draft_source = note.source.clone();
        self.draft_verified = note.verified;
        self.draft_body = note.body.clone();
    }
}

pub fn show(ui: &mut Ui, state: &mut MemoryStudioState) -> Option<MemoryAction> {
    let mut action = None;
    let avail_w = ui.available_width();
    let list_w = (avail_w * 0.32).clamp(220.0, 310.0);

    egui::SidePanel::left("memory-list-col")
        .resizable(true)
        .default_width(list_w)
        .width_range(200.0..=360.0)
        .frame(
            egui::Frame::none()
                .fill(theme::panel())
                .inner_margin(egui::Margin::same(12.0)),
        )
        .show_inside(ui, |ui| {
            // Header row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("MEMORY STUDIO")
                        .color(theme::faint())
                        .strong()
                        .size(10.5),
                );
                crate::ui::pill_badge(
                    ui,
                    &format!("{} notes", state.notes.len()),
                    theme::quad_colors()[0],
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::ui::ghost_button(ui, "↻")
                        .on_hover_text("Reload AGENTMEM & AURA.md from disk")
                        .clicked()
                    {
                        action = Some(MemoryAction::Refresh);
                    }
                });
            });
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(state.store_dir.display().to_string())
                        .color(theme::dim())
                        .monospace()
                        .size(10.5),
                )
                .truncate(),
            );
            ui.add_space(8.0);

            // Primary action: New Note
            if crate::ui::primary_button(ui, "+  New memory note", true).clicked() {
                state.start_new_note();
            }
            ui.add_space(6.0);

            // Standing Rules (AURA.md) pinned card
            let aura_selected = state.selected == SelectedMemory::AuraMd;
            let (ar, a_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
            let a_resp = a_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if ui.is_rect_visible(ar) {
                let fill = if aura_selected {
                    theme::accent_soft()
                } else if a_resp.hovered() {
                    theme::card_elevated()
                } else {
                    theme::card()
                };
                let stroke = if aura_selected {
                    theme::accent()
                } else {
                    theme::border_subtle()
                };
                ui.painter().rect_filled(ar, Rounding::same(7.0), fill);
                ui.painter()
                    .rect_stroke(ar, Rounding::same(7.0), Stroke::new(1.0_f32, stroke));
                let card_clip = egui::Rect::from_min_max(
                    egui::pos2(ar.left() + 10.0, ar.top()),
                    egui::pos2(ar.right() - 8.0, ar.bottom()),
                );
                ui.painter().with_clip_rect(card_clip).text(
                    egui::pos2(ar.left() + 10.0, ar.top() + 14.0),
                    egui::Align2::LEFT_CENTER,
                    "AURA.md  ·  Standing Rules",
                    egui::FontId::proportional(12.2),
                    if aura_selected {
                        theme::accent()
                    } else {
                        theme::text()
                    },
                );
                ui.painter().with_clip_rect(card_clip).text(
                    egui::pos2(ar.left() + 10.0, ar.top() + 30.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{} chars · active in normal chats", state.aura_md.chars().count()),
                    egui::FontId::proportional(10.5),
                    theme::dim(),
                );
            }
            if a_resp.clicked() {
                state.selected = SelectedMemory::AuraMd;
                state.banner = None;
            }

            ui.add_space(8.0);
            // Inset search box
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
                                    .hint("Search notes…")
                                    .frame(false)
                                    .width(w),
                            );
                        },
                    );
                });
            ui.add_space(6.0);

            // Type filter pills
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for (id, lbl) in [
                    ("all", "All"),
                    ("project", "Project"),
                    ("user", "User"),
                    ("feedback", "Feedback"),
                    ("reference", "Ref"),
                ] {
                    let active = state.type_filter == id;
                    if crate::ui::clickable_pill(ui, lbl, theme::text_secondary(), active).clicked()
                    {
                        state.type_filter = id.to_string();
                    }
                }
            });
            ui.add_space(6.0);

            let filtered: Vec<MemoryNote> = memory::filter_notes(
                &state.notes,
                &state.query,
                Some(state.type_filter.as_str()),
            )
            .into_iter()
            .cloned()
            .collect();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    if filtered.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("No matching memory notes.")
                                .color(theme::faint())
                                .italics()
                                .small(),
                        );
                    }
                    for note in &filtered {
                        let selected =
                            matches!(&state.selected, SelectedMemory::Note(f) if f == &note.filename);
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 44.0),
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
                            let dot_col = if note.verified {
                                theme::ok()
                            } else {
                                theme::dim()
                            };
                            ui.painter().circle_filled(
                                egui::pos2(rect.left() + 12.0, rect.top() + 15.0),
                                3.0,
                                dot_col,
                            );
                            let clip = egui::Rect::from_min_max(
                                egui::pos2(rect.left() + 20.0, rect.top()),
                                egui::pos2(rect.right() - 8.0, rect.bottom()),
                            );
                            ui.painter().with_clip_rect(clip).text(
                                egui::pos2(rect.left() + 20.0, rect.top() + 15.0),
                                egui::Align2::LEFT_CENTER,
                                &note.name,
                                egui::FontId::proportional(12.2),
                                if selected { theme::accent() } else { theme::text() },
                            );
                            let sub = format!(
                                "{} · {} · {} chars",
                                note.note_type,
                                note.source,
                                note.char_count()
                            );
                            ui.painter().with_clip_rect(clip).text(
                                egui::pos2(rect.left() + 20.0, rect.top() + 31.0),
                                egui::Align2::LEFT_CENTER,
                                sub,
                                egui::FontId::proportional(10.5),
                                theme::dim(),
                            );
                        }
                        if resp.clicked() {
                            state.select_note(note);
                        }
                    }
                });
        });

    // Right pane: Editor for AURA.md or selected note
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

            match state.selected.clone() {
                SelectedMemory::AuraMd => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("AURA.md — Standing Rules")
                                .color(theme::text())
                                .strong()
                                .size(17.5),
                        );
                        crate::ui::pill_badge(
                            ui,
                            &format!("{} chars · unlimited", state.aura_md.chars().count()),
                            theme::quad_colors()[0],
                        );
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} · Injected into normal sessions (stripped in Blank Slate mode).",
                                memory::aura_md_path().display()
                            ))
                            .color(theme::dim())
                            .size(11.3),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui::primary_button(ui, "Save AURA.md", true).clicked() {
                            action = Some(MemoryAction::SaveAuraMd(state.aura_md.clone()));
                        }
                        if crate::ui::ghost_button(ui, "Insert in chat").clicked() {
                            action = Some(MemoryAction::InsertInChat(state.aura_md.clone()));
                        }
                    });
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let resp = crate::ui::text_edit(
                                ui,
                                &mut state.aura_md,
                                crate::ui::TextEditSpec::multiline()
                                    .code()
                                    .rows(24)
                                    .width(f32::INFINITY)
                                    .hint("# Standing rules, preferences, and persistent context…"),
                            );
                            if resp.changed() {
                                state.aura_md_dirty = true;
                            }
                        });
                }
                SelectedMemory::Note(_) | SelectedMemory::NewDraft => {
                    let is_new = state.selected == SelectedMemory::NewDraft;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(if is_new {
                                "New Shared Memory Note"
                            } else {
                                state.draft_name.as_str()
                            })
                            .color(theme::text())
                            .strong()
                            .size(17.5),
                        );
                        crate::ui::pill_badge(
                            ui,
                            &format!(
                                "Unlimited · {} chars · {} words",
                                state.draft_body.chars().count(),
                                state.draft_body.split_whitespace().count()
                            ),
                            theme::quad_colors()[0],
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let can_save = !state.draft_name.trim().is_empty()
                            || !state.draft_body.trim().is_empty();
                        if crate::ui::primary_button(ui, "Save note", can_save).clicked() {
                            action = Some(MemoryAction::SaveNote(MemoryNote {
                                filename: state.draft_filename.clone(),
                                name: state.draft_name.clone(),
                                description: state.draft_description.clone(),
                                note_type: state.draft_type.clone(),
                                source: state.draft_source.clone(),
                                verified: state.draft_verified,
                                modified: String::new(),
                                body: state.draft_body.clone(),
                                path: PathBuf::new(),
                            }));
                        }
                        if crate::ui::ghost_button(ui, "Insert in chat").clicked() {
                            let snippet = format!(
                                "[Memory: {}]\n{}",
                                state.draft_name.trim(),
                                state.draft_body.trim()
                            );
                            action = Some(MemoryAction::InsertInChat(snippet));
                        }
                        if !is_new
                            && crate::ui::clickable_pill(ui, "Delete", theme::danger(), false)
                                .clicked()
                        {
                            action = Some(MemoryAction::DeleteNote(state.draft_filename.clone()));
                        }
                    });
                    ui.add_space(8.0);

                    // Metadata bar
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Name").color(theme::dim()).small());
                        crate::ui::text_edit(
                            ui,
                            &mut state.draft_name,
                            crate::ui::TextEditSpec::singleline()
                                .width(200.0)
                                .hint("e.g. deployment-preferences"),
                        );
                        ui.label(RichText::new("Type").color(theme::dim()).small());
                        egui::ComboBox::from_id_salt("mem-type")
                            .width(96.0)
                            .selected_text(&state.draft_type)
                            .show_ui(ui, |ui| {
                                for t in ["project", "user", "feedback", "reference", "reasoning"] {
                                    ui.selectable_value(&mut state.draft_type, t.to_string(), t);
                                }
                            });
                        ui.label(RichText::new("Source").color(theme::dim()).small());
                        egui::ComboBox::from_id_salt("mem-source")
                            .width(102.0)
                            .selected_text(&state.draft_source)
                            .show_ui(ui, |ui| {
                                for s in ["observed", "instructed", "inferred", "remembered", "hypothesis"] {
                                    ui.selectable_value(&mut state.draft_source, s.to_string(), s);
                                }
                            });
                        ui.checkbox(&mut state.draft_verified, "Verified");
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Summary").color(theme::dim()).small());
                        let w = ui.available_width().max(160.0);
                        crate::ui::text_edit(
                            ui,
                            &mut state.draft_description,
                            crate::ui::TextEditSpec::singleline()
                                .width(w)
                                .hint("One-line index summary stored in MEMORY.md…"),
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
                                    .hint("Write unlimited plain-file Markdown memory (secrets are automatically refused)…"),
                            );
                        });
                }
            }
        });

    action
}
