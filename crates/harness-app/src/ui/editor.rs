//! Multi-tab syntax-highlighted code and text editor for Aura Harness.
//!
//! Features `syntect` syntax highlighting (cached per buffer), pixel-aligned
//! line numbers derived from `galley.rows`, `Ctrl+S` save, `Ctrl+W` close with
//! unsaved guard, `Ctrl+F` Find & Replace, `Ctrl+G` Go to Line, `Tab`/`Shift+Tab`
//! indentation, word wrap, font zoom, disk change detection, and `Ask AI`.

use crate::theme;
use crate::ui;
use eframe::egui;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

const MAX_HIGHLIGHT_BYTES: usize = 400_000;
const MAX_OPEN_BYTES: u64 = 5 * 1024 * 1024;
const DISK_POLL_SECS: u64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WorkspaceMode {
    #[default]
    Chat,
    Split,
    Code,
    Plan,
}

impl WorkspaceMode {
    pub fn has_editor(self) -> bool {
        matches!(self, WorkspaceMode::Split | WorkspaceMode::Code)
    }

    pub fn has_chat(self) -> bool {
        matches!(self, WorkspaceMode::Chat | WorkspaceMode::Split)
    }

    pub fn is_plan(self) -> bool {
        matches!(self, WorkspaceMode::Plan)
    }
}

pub enum EditorAction {
    None,
    SavedFile(PathBuf),
    RequestOpenDialog,
    RequestSaveDialog { close_tab_after: Option<usize> },
    AskAi(String),
}

struct SyntaxAssets {
    ps: SyntaxSet,
    ts: ThemeSet,
}

static SYNTAX_ASSETS: OnceLock<SyntaxAssets> = OnceLock::new();

fn assets() -> &'static SyntaxAssets {
    SYNTAX_ASSETS.get_or_init(|| SyntaxAssets {
        ps: SyntaxSet::load_defaults_newlines(),
        ts: ThemeSet::load_defaults(),
    })
}

fn pick_syntect_theme(is_dark: bool) -> &'static Theme {
    let a = assets();
    let preferred = if is_dark {
        ["base16-ocean.dark", "Solarized (dark)", "base16-eighties.dark"]
    } else {
        ["InspiredGitHub", "base16-ocean.light", "Solarized (light)"]
    };
    for name in preferred {
        if let Some(t) = a.ts.themes.get(name) {
            return t;
        }
    }
    a.ts
        .themes
        .values()
        .next()
        .expect("syntect default themes non-empty")
}

#[derive(Clone)]
struct GalleyCacheEntry {
    key: GalleyCacheKey,
    galley: Arc<egui::Galley>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GalleyCacheKey {
    text_hash: u64,
    text_len: usize,
    syntax_name: String,
    is_dark: bool,
    wrap_bits: u32,
    font_bits: u32,
}

pub struct EditorBuffer {
    pub id: usize,
    pub path: Option<PathBuf>,
    pub title: String,
    pub content: String,
    pub saved_content: String,
    pub syntax_name: String,
    pub indent_width: usize,
    pub cursor_chars: Option<(usize, usize)>,
    pub disk_mtime: Option<SystemTime>,
    pub disk_changed_notice: bool,
    pub last_disk_check: Instant,
    pending_jump_chars: Option<(usize, usize)>,
    cache: Option<GalleyCacheEntry>,
}

impl EditorBuffer {
    pub fn is_dirty(&self) -> bool {
        self.content != self.saved_content
    }

    pub fn display_title(&self) -> String {
        if self.is_dirty() {
            format!("● {}", self.title)
        } else {
            self.title.clone()
        }
    }
}

pub struct EditorState {
    pub buffers: Vec<EditorBuffer>,
    pub active_tab: usize,
    pub word_wrap: bool,
    pub font_size: f32,
    pub find_open: bool,
    pub replace_open: bool,
    pub find_query: String,
    pub replace_query: String,
    pub case_sensitive: bool,
    pub goto_open: bool,
    pub goto_input: String,
    pub confirm_close_idx: Option<usize>,
    pub status_message: Option<(String, bool, Instant)>,
    pub editor_focused: bool,
    focus_editor_pending: bool,
    focus_find_pending: bool,
    focus_goto_pending: bool,
    tab_scroll_pending: bool,
    next_id: usize,
    untitled_seq: usize,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            buffers: Vec::new(),
            active_tab: 0,
            word_wrap: false,
            font_size: 13.0,
            find_open: false,
            replace_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            case_sensitive: false,
            goto_open: false,
            goto_input: String::new(),
            confirm_close_idx: None,
            status_message: None,
            editor_focused: false,
            focus_editor_pending: false,
            focus_find_pending: false,
            focus_goto_pending: false,
            tab_scroll_pending: true,
            next_id: 1,
            untitled_seq: 1,
        }
    }
}

impl EditorState {
    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = Some((msg.into(), is_error, Instant::now()));
    }

    pub fn new_untitled(&mut self) {
        let seq = self.untitled_seq;
        self.untitled_seq = self.untitled_seq.saturating_add(1);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let buf = EditorBuffer {
            id,
            path: None,
            title: format!("untitled-{seq}.txt"),
            content: String::new(),
            saved_content: String::new(),
            syntax_name: "Plain Text".to_string(),
            indent_width: 4,
            cursor_chars: Some((0, 0)),
            disk_mtime: None,
            disk_changed_notice: false,
            last_disk_check: Instant::now(),
            pending_jump_chars: Some((0, 0)),
            cache: None,
        };
        self.buffers.push(buf);
        self.active_tab = self.buffers.len() - 1;
        self.confirm_close_idx = None;
        self.focus_editor_pending = true;
        self.tab_scroll_pending = true;
    }

    pub fn open_file(&mut self, path: &Path) -> Result<(), String> {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if let Some(idx) = self.buffers.iter().position(|b| {
            b.path
                .as_ref()
                .is_some_and(|p| p == &canonical || p == path)
        }) {
            self.active_tab = idx;
            self.focus_editor_pending = true;
            return Ok(());
        }

        let meta = std::fs::metadata(path).map_err(|e| format!("Cannot stat {}: {e}", path.display()))?;
        if meta.len() > MAX_OPEN_BYTES {
            return Err(format!(
                "{} is {:.1} MB (max 5.0 MB for editor)",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
                meta.len() as f64 / (1024.0 * 1024.0)
            ));
        }

        let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        if bytes.iter().take(4096).any(|&b| b == 0) {
            return Err(format!(
                "{} appears to be a binary file",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("file")
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("{} is not valid UTF-8 text", path.display()))?;
        let normalized = text.replace("\r\n", "\n");
        let syntax_name = detect_syntax_name(Some(path), &normalized);
        let indent_width = default_indent_width(Some(path));
        let mtime = meta.modified().ok();

        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();

        self.buffers.push(EditorBuffer {
            id,
            path: Some(canonical),
            title,
            content: normalized.clone(),
            saved_content: normalized,
            syntax_name,
            indent_width,
            cursor_chars: Some((0, 0)),
            disk_mtime: mtime,
            disk_changed_notice: false,
            last_disk_check: Instant::now(),
            pending_jump_chars: Some((0, 0)),
            cache: None,
        });
        self.active_tab = self.buffers.len() - 1;
        self.confirm_close_idx = None;
        self.focus_editor_pending = true;
        self.tab_scroll_pending = true;
        Ok(())
    }

    /// Saves the active buffer if it already has a path on disk.
    /// Returns `None` if it is an untitled buffer (caller should prompt Save As)
    /// or if writing to disk failed.
    pub fn save_active_known(&mut self) -> Option<PathBuf> {
        let path = self.buffers.get(self.active_tab)?.path.clone()?;
        self.write_buffer_to(self.active_tab, &path)
    }

    /// Saves the active buffer to an explicit path (e.g. chosen from AsyncFileDialog).
    pub fn save_active_as(&mut self, target_path: &Path) -> Option<PathBuf> {
        self.write_buffer_to(self.active_tab, target_path)
    }

    fn write_buffer_to(&mut self, idx: usize, target_path: &Path) -> Option<PathBuf> {
        let buf = self.buffers.get_mut(idx)?;
        if let Err(e) = std::fs::write(target_path, &buf.content) {
            self.set_status(format!("Save failed: {e}"), true);
            return None;
        }

        let canonical = target_path
            .canonicalize()
            .unwrap_or_else(|_| target_path.to_path_buf());
        buf.title = canonical
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&buf.title)
            .to_string();
        buf.syntax_name = detect_syntax_name(Some(&canonical), &buf.content);
        buf.indent_width = default_indent_width(Some(&canonical));
        buf.saved_content = buf.content.clone();
        buf.disk_mtime = std::fs::metadata(&canonical)
            .ok()
            .and_then(|m| m.modified().ok());
        buf.disk_changed_notice = false;
        buf.path = Some(canonical.clone());
        let saved_name = buf.title.clone();
        self.set_status(format!("Saved {saved_name}"), false);
        Some(canonical)
    }

    pub fn request_close_tab(&mut self, index: usize) {
        let Some(buf) = self.buffers.get(index) else {
            return;
        };
        if buf.is_dirty() {
            self.active_tab = index;
            self.confirm_close_idx = Some(index);
        } else {
            self.force_close_tab(index);
        }
    }

    pub fn force_close_tab(&mut self, index: usize) {
        if index >= self.buffers.len() {
            return;
        }
        self.buffers.remove(index);
        self.confirm_close_idx = None;
        if self.buffers.is_empty() {
            self.active_tab = 0;
            self.editor_focused = false;
        } else if self.active_tab >= self.buffers.len() {
            self.active_tab = self.buffers.len() - 1;
        } else if index < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
    }

    pub fn poll_active_disk_changes(&mut self) {
        let Some(buf) = self.buffers.get_mut(self.active_tab) else {
            return;
        };
        if buf.last_disk_check.elapsed().as_secs() < DISK_POLL_SECS {
            return;
        }
        buf.last_disk_check = Instant::now();
        let Some(path) = buf.path.clone() else {
            return;
        };
        let Ok(meta) = std::fs::metadata(&path) else {
            return;
        };
        let Ok(mtime) = meta.modified() else {
            return;
        };
        if buf.disk_mtime.is_some_and(|prev| prev != mtime) {
            if !buf.is_dirty() && meta.len() <= MAX_OPEN_BYTES {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    let norm = raw.replace("\r\n", "\n");
                    buf.content = norm.clone();
                    buf.saved_content = norm;
                    buf.disk_mtime = Some(mtime);
                    buf.disk_changed_notice = false;
                    buf.cache = None;
                }
            } else {
                buf.disk_changed_notice = true;
            }
        }
    }

    pub fn active_buffer(&self) -> Option<&EditorBuffer> {
        self.buffers.get(self.active_tab)
    }

    pub fn active_buffer_mut(&mut self) -> Option<&mut EditorBuffer> {
        self.buffers.get_mut(self.active_tab)
    }

    pub fn focus_active(&mut self) {
        if !self.buffers.is_empty() {
            self.focus_editor_pending = true;
        }
    }
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut EditorState,
    project_dir: &Path,
    terminal_focused: bool,
) -> EditorAction {
    state.poll_active_disk_changes();
    let mut action = EditorAction::None;

    // ── Editor keyboard shortcuts (avoiding conflicts when terminal is active) ──
    if !terminal_focused {
        handle_global_editor_shortcuts(ui, state, &mut action);
    }

    // ── Top tab bar & file actions ────────────────────────────────────────────
    egui::Frame::none()
        .fill(theme::panel())
        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
        .show(ui, |ui| {
            show_tab_bar(ui, state, project_dir, &mut action);
        });

    // ── Unsaved close confirmation strip ──────────────────────────────────────
    if let Some(close_idx) = state.confirm_close_idx {
        if let Some(title) = state.buffers.get(close_idx).map(|b| b.title.clone()) {
            egui::Frame::none()
                .fill(theme::warn().gamma_multiply(0.14))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .stroke(egui::Stroke::new(1.0_f32, theme::warn().gamma_multiply(0.4)))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            theme::warn(),
                            format!("Save changes to `{title}` before closing?"),
                        );
                        if ui::primary_button(ui, "Save", true).clicked() {
                            state.active_tab = close_idx;
                            if state.active_buffer().is_some_and(|b| b.path.is_some()) {
                                if let Some(p) = state.save_active_known() {
                                    action = EditorAction::SavedFile(p);
                                    state.force_close_tab(close_idx);
                                }
                            } else {
                                action = EditorAction::RequestSaveDialog {
                                    close_tab_after: Some(close_idx),
                                };
                            }
                        }
                        if ui::ghost_button(ui, "Discard").clicked() {
                            state.force_close_tab(close_idx);
                        }
                        if ui::ghost_button(ui, "Cancel").clicked() {
                            state.confirm_close_idx = None;
                        }
                    });
                });
        } else {
            state.confirm_close_idx = None;
        }
    }

    // ── Disk changed warning strip (only if buffer is dirty) ──────────────────
    let disk_notice = state
        .active_buffer()
        .is_some_and(|b| b.disk_changed_notice && b.path.is_some());
    if disk_notice {
        egui::Frame::none()
            .fill(theme::info().gamma_multiply(0.14))
            .inner_margin(egui::Margin::symmetric(10.0, 5.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        theme::info(),
                        "File changed on disk while you have unsaved edits.",
                    );
                    if ui::ghost_button(ui, "Reload from disk").clicked() {
                        if let Some(buf) = state.active_buffer_mut() {
                            if let Some(p) = buf.path.clone() {
                                if let Ok(raw) = std::fs::read_to_string(&p) {
                                    let norm = raw.replace("\r\n", "\n");
                                    buf.content = norm.clone();
                                    buf.saved_content = norm;
                                    buf.disk_mtime = std::fs::metadata(&p)
                                        .ok()
                                        .and_then(|m| m.modified().ok());
                                    buf.disk_changed_notice = false;
                                    buf.cache = None;
                                }
                            }
                        }
                    }
                    if ui::ghost_button(ui, "Dismiss").clicked() {
                        if let Some(buf) = state.active_buffer_mut() {
                            buf.disk_changed_notice = false;
                        }
                    }
                });
            });
    }

    // ── Find & Replace / Go to Line bars ──────────────────────────────────────
    if state.find_open && !state.buffers.is_empty() {
        show_find_bar(ui, state);
    }
    if state.goto_open && !state.buffers.is_empty() {
        show_goto_bar(ui, state);
    }

    // ── Empty state or active document view ───────────────────────────────────
    if state.buffers.is_empty() {
        state.editor_focused = false;
        show_empty_state(ui, state, &mut action);
        return action;
    }

    // Render scrollable editor body BEFORE the status bar with a strict clip rect
    // so gutter/text rows paint cleanly behind and never bleed over the status bar.
    let status_h = 30.0_f32;
    let body_h = (ui.available_height() - status_h).max(80.0);
    let (_, body_rect) = ui.allocate_space(egui::vec2(ui.available_width(), body_h));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body_rect), |ui| {
        ui.set_clip_rect(body_rect);
        show_active_buffer(ui, state);
    });

    show_status_bar(ui, state, project_dir);
    action
}

fn handle_global_editor_shortcuts(
    ui: &mut egui::Ui,
    state: &mut EditorState,
    action: &mut EditorAction,
) {
    let save = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S));
    if save && !state.buffers.is_empty() {
        if state.active_buffer().is_some_and(|b| b.path.is_some()) {
            if let Some(p) = state.save_active_known() {
                *action = EditorAction::SavedFile(p);
            }
        } else {
            *action = EditorAction::RequestSaveDialog {
                close_tab_after: None,
            };
        }
    }
    let find = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F));
    if find && !state.buffers.is_empty() {
        // Seed search box with current selection if any
        if let Some(buf) = state.active_buffer() {
            if let Some(sel) = selected_slice(&buf.content, buf.cursor_chars) {
                if !sel.contains('\n') && sel.len() <= 120 {
                    state.find_query = sel;
                }
            }
        }
        state.find_open = true;
        state.goto_open = false;
        state.focus_find_pending = true;
    }
    let replace = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::H));
    if replace && !state.buffers.is_empty() {
        state.find_open = true;
        state.replace_open = true;
        state.goto_open = false;
        state.focus_find_pending = true;
    }
    let goto = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::G));
    if goto && !state.buffers.is_empty() {
        state.goto_open = true;
        state.find_open = false;
        state.focus_goto_pending = true;
    }
    let close_tab = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::W));
    if close_tab && !state.buffers.is_empty() {
        state.request_close_tab(state.active_tab);
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if esc && (state.find_open || state.goto_open) {
        state.find_open = false;
        state.goto_open = false;
        state.focus_editor_pending = true;
    }
    if state.editor_focused || state.find_open {
        let zoom_in = ui.input(|i| {
            i.modifiers.command
                && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals))
        });
        let zoom_out = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Minus));
        if zoom_in {
            state.font_size = (state.font_size + 1.0).min(24.0);
        } else if zoom_out {
            state.font_size = (state.font_size - 1.0).max(9.5);
        }
    }
}

fn show_tab_bar(
    ui: &mut egui::Ui,
    state: &mut EditorState,
    project_dir: &Path,
    action: &mut EditorAction,
) {
    let mut select_idx: Option<usize> = None;
    let mut close_idx: Option<usize> = None;
    let mut create_new = false;
    let total_w = ui.available_width();
    let scroll_active = std::mem::take(&mut state.tab_scroll_pending);

    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let is_dirty = state.active_buffer().is_some_and(|b| b.is_dirty());
            let has_buf = !state.buffers.is_empty();

            if has_buf
                && ui::clickable_pill(ui, "Ask AI", theme::accent(), true)
                    .on_hover_text("Send selection or active file snippet to the chat composer")
                    .clicked()
            {
                if let Some(buf) = state.active_buffer() {
                    let msg = format_buffer_for_ai(buf, project_dir);
                    if !msg.is_empty() {
                        *action = EditorAction::AskAi(msg);
                    }
                }
            }

            if has_buf {
                let save_fg = if is_dirty {
                    theme::accent()
                } else {
                    theme::text_secondary()
                };
                if ui::clickable_pill(ui, "Save", save_fg, is_dirty)
                    .on_hover_text("Save file (Ctrl+S)")
                    .clicked()
                {
                    if state.active_buffer().is_some_and(|b| b.path.is_some()) {
                        if let Some(p) = state.save_active_known() {
                            *action = EditorAction::SavedFile(p);
                        }
                    } else {
                        *action = EditorAction::RequestSaveDialog {
                            close_tab_after: None,
                        };
                    }
                }
            }

            if ui::ghost_button(ui, "Open…")
                .on_hover_text("Open file from disk")
                .clicked()
            {
                *action = EditorAction::RequestOpenDialog;
            }

            if has_buf
                && ui::ghost_button(ui, "Find")
                    .on_hover_text("Find & Replace (Ctrl+F / Ctrl+H)")
                    .clicked()
            {
                state.find_open = !state.find_open;
                state.goto_open = false;
                if state.find_open {
                    state.focus_find_pending = true;
                }
            }

            if has_buf && total_w >= 540.0 {
                if ui::ghost_button(ui, "A+").on_hover_text("Zoom in (Ctrl+=)").clicked() {
                    state.font_size = (state.font_size + 1.0).min(24.0);
                }
                if ui::ghost_button(ui, "A-").on_hover_text("Zoom out (Ctrl+-)").clicked() {
                    state.font_size = (state.font_size - 1.0).max(9.5);
                }
            }

            // Scrollable tabs claim exact remaining space on the left.
            let tab_strip_w = (ui.available_width() - 4.0).max(80.0);
            ui.allocate_ui_with_layout(
                egui::vec2(tab_strip_w, 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("editor-tabs-scroll")
                        .max_width(tab_strip_w)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                for (i, buf) in state.buffers.iter().enumerate() {
                                    let active = i == state.active_tab;
                                    let fill = if active { theme::card() } else { theme::bg() };
                                    let stroke_col = if active {
                                        theme::border_strong()
                                    } else {
                                        theme::border_subtle()
                                    };
                                    let label_col = if buf.is_dirty() {
                                        theme::warn()
                                    } else if active {
                                        theme::text()
                                    } else {
                                        theme::dim()
                                    };

                                    let frame_resp = egui::Frame::none()
                                        .fill(fill)
                                        .stroke(egui::Stroke::new(1.0_f32, stroke_col))
                                        .rounding(egui::Rounding::same(5.0))
                                        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                let tab_lbl = ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(buf.display_title())
                                                            .size(11.5)
                                                            .color(label_col),
                                                    )
                                                    .sense(egui::Sense::click()),
                                                );
                                                let tab_lbl = if let Some(p) = &buf.path {
                                                    tab_lbl.on_hover_text(p.display().to_string())
                                                } else {
                                                    tab_lbl
                                                };
                                                if tab_lbl.clicked() {
                                                    select_idx = Some(i);
                                                }
                                                let close_lbl = ui
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new("×")
                                                                .size(12.0)
                                                                .color(theme::dim()),
                                                        )
                                                        .sense(egui::Sense::click()),
                                                    )
                                                    .on_hover_text("Close tab (Ctrl+W)");
                                                if close_lbl.clicked() {
                                                    close_idx = Some(i);
                                                }
                                            });
                                        });
                                    if active && scroll_active {
                                        frame_resp.response.scroll_to_me(None);
                                    }
                                }

                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("+")
                                                .size(12.5)
                                                .color(theme::text_secondary()),
                                        )
                                        .frame(false)
                                        .min_size(egui::vec2(20.0, 20.0)),
                                    )
                                    .on_hover_text("New scratch buffer")
                                    .clicked()
                                {
                                    create_new = true;
                                }
                            });
                        });
                },
            );
        },
    );

    if create_new {
        state.new_untitled();
    }
    if let Some(i) = select_idx {
        state.active_tab = i;
        state.focus_editor_pending = true;
        state.tab_scroll_pending = true;
    }
    if let Some(i) = close_idx {
        state.request_close_tab(i);
    }
}

fn show_find_bar(ui: &mut egui::Ui, state: &mut EditorState) {
    let matches = state
        .active_buffer()
        .map(|b| find_all_char_ranges(&b.content, &state.find_query, state.case_sensitive))
        .unwrap_or_default();

    let current_cursor = state
        .active_buffer()
        .and_then(|b| b.cursor_chars)
        .map(|(a, b)| a.min(b))
        .unwrap_or(0);
    let active_match_num = matches
        .iter()
        .position(|&(s, _)| s == current_cursor)
        .map(|i| i + 1);

    egui::Frame::none()
        .fill(theme::panel())
        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let toggle_lbl = if state.replace_open { "▾" } else { "▸" };
                    if ui::ghost_button(ui, toggle_lbl)
                        .on_hover_text("Toggle Replace row")
                        .clicked()
                    {
                        state.replace_open = !state.replace_open;
                    }

                    let find_resp = ui::text_edit(
                        ui,
                        &mut state.find_query,
                        ui::TextEditSpec::singleline()
                            .hint("Find in file…")
                            .width(210.0),
                    );
                    if state.focus_find_pending {
                        find_resp.request_focus();
                        state.focus_find_pending = false;
                    }
                    let enter = find_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    let count_str = if state.find_query.is_empty() {
                        "—".to_string()
                    } else if matches.is_empty() {
                        "0 matches".to_string()
                    } else if let Some(n) = active_match_num {
                        format!("{n} / {}", matches.len())
                    } else {
                        format!("{} matches", matches.len())
                    };
                    let count_col = if !state.find_query.is_empty() && matches.is_empty() {
                        theme::warn()
                    } else {
                        theme::dim()
                    };
                    ui.label(egui::RichText::new(count_str).small().color(count_col));

                    if ui::clickable_pill(ui, "Aa", theme::dim(), state.case_sensitive)
                        .on_hover_text("Match case")
                        .clicked()
                    {
                        state.case_sensitive = !state.case_sensitive;
                    }

                    if (ui::ghost_button(ui, "↑ Prev").clicked()
                        || (enter && ui.input(|i| i.modifiers.shift)))
                        && !matches.is_empty()
                    {
                        let target = matches
                            .iter()
                            .rev()
                            .find(|&&(s, _)| s < current_cursor)
                            .or_else(|| matches.last())
                            .copied();
                        if let (Some((s, e)), Some(buf)) = (target, state.active_buffer_mut()) {
                            buf.pending_jump_chars = Some((s, e));
                            buf.cursor_chars = Some((s, e));
                        }
                    }

                    if (ui::ghost_button(ui, "↓ Next").clicked()
                        || (enter && !ui.input(|i| i.modifiers.shift)))
                        && !matches.is_empty()
                    {
                        let target = matches
                            .iter()
                            .find(|&&(s, _)| s > current_cursor)
                            .or_else(|| matches.first())
                            .copied();
                        if let (Some((s, e)), Some(buf)) = (target, state.active_buffer_mut()) {
                            buf.pending_jump_chars = Some((s, e));
                            buf.cursor_chars = Some((s, e));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::ghost_button(ui, "✕").clicked() {
                            state.find_open = false;
                            state.focus_editor_pending = true;
                        }
                    });
                });

                if state.replace_open {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(26.0);
                        let _ = ui::text_edit(
                            ui,
                            &mut state.replace_query,
                            ui::TextEditSpec::singleline()
                                .hint("Replace with…")
                                .width(210.0),
                        );

                        if ui::ghost_button(ui, "Replace").clicked() && !matches.is_empty() {
                            let target = matches
                                .iter()
                                .find(|&&(s, _)| s >= current_cursor)
                                .or_else(|| matches.first())
                                .copied();
                            let rep = state.replace_query.clone();
                            if let (Some((cs, ce)), Some(buf)) = (target, state.active_buffer_mut()) {
                                let bs = char_to_byte_idx(&buf.content, cs);
                                let be = char_to_byte_idx(&buf.content, ce);
                                buf.content.replace_range(bs..be, &rep);
                                let new_end = cs + rep.chars().count();
                                buf.pending_jump_chars = Some((new_end, new_end));
                                buf.cursor_chars = Some((new_end, new_end));
                            }
                        }

                        if ui::ghost_button(ui, "Replace All").clicked() && !matches.is_empty() {
                            let query = state.find_query.clone();
                            let rep = state.replace_query.clone();
                            let case = state.case_sensitive;
                            if let Some(buf) = state.active_buffer_mut() {
                                let replaced = replace_all_text(&buf.content, &query, &rep, case);
                                buf.content = replaced;
                                buf.pending_jump_chars = Some((0, 0));
                            }
                        }
                    });
                }
            });
        });
}

fn show_goto_bar(ui: &mut egui::Ui, state: &mut EditorState) {
    egui::Frame::none()
        .fill(theme::panel())
        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(egui::RichText::new("Go to line (:col):").small().color(theme::dim()));
                let resp = ui::text_edit(
                    ui,
                    &mut state.goto_input,
                    ui::TextEditSpec::singleline()
                        .hint("e.g. 42 or 42:10")
                        .width(140.0),
                );
                if state.focus_goto_pending {
                    resp.request_focus();
                    state.focus_goto_pending = false;
                }
                let submitted =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if submitted || ui::ghost_button(ui, "Jump").clicked() {
                    if let Some((line, col)) = parse_line_col(&state.goto_input) {
                        if let Some(buf) = state.active_buffer_mut() {
                            let idx = line_col_to_char_offset(&buf.content, line, col);
                            buf.pending_jump_chars = Some((idx, idx));
                            buf.cursor_chars = Some((idx, idx));
                        }
                        state.goto_open = false;
                        state.focus_editor_pending = true;
                    }
                }
                if ui::ghost_button(ui, "✕").clicked() {
                    state.goto_open = false;
                    state.focus_editor_pending = true;
                }
            });
        });
}

fn show_empty_state(ui: &mut egui::Ui, state: &mut EditorState, action: &mut EditorAction) {
    egui::Frame::none()
        .fill(editor_surface_bg())
        .show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height().max(120.0) * 0.24);
                    ui.label(
                        egui::RichText::new("Aura Code Editor")
                            .size(18.0)
                            .strong()
                            .color(theme::text()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Click any file in Inspector -> Files, create a new buffer, or open from disk.",
                        )
                        .size(12.5)
                        .color(theme::dim()),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 210.0).max(0.0) * 0.5);
                        if ui::primary_button(ui, "+ New file", true).clicked() {
                            state.new_untitled();
                        }
                        if ui::ghost_button(ui, "Open file…").clicked() {
                            *action = EditorAction::RequestOpenDialog;
                        }
                    });
                    ui.add_space(16.0);
                    ui.label(
                        egui::RichText::new(
                            "Ctrl+S Save  ·  Ctrl+F Find  ·  Ctrl+G Line  ·  Tab Indent  ·  Ctrl+J Terminal  ·  Ctrl+E View",
                        )
                        .small()
                        .color(theme::faint()),
                    );
                });
            });
        });
}

fn show_active_buffer(ui: &mut egui::Ui, state: &mut EditorState) {
    let font_size = state.font_size;
    let word_wrap = state.word_wrap;
    let focus_pending = state.focus_editor_pending;
    state.focus_editor_pending = false;
    let find_open = state.find_open;
    let find_query = state.find_query.clone();
    let case_sensitive = state.case_sensitive;

    let Some(buf) = state.buffers.get_mut(state.active_tab) else {
        return;
    };

    let editor_id = ui.id().with(("aura-code-editor", buf.id));
    let is_dark = theme::is_dark();
    let font_id = egui::FontId::monospace(font_size);

    // Handle Tab / Shift+Tab indentation BEFORE TextEdit renders so TextEdit
    // doesn't skip or consume focus traversal on Tab.
    if ui.memory(|m| m.has_focus(editor_id)) {
        let tab_pressed = ui.input(|i| i.key_pressed(egui::Key::Tab) && !i.modifiers.ctrl);
        if tab_pressed {
            let dedent = ui.input(|i| i.modifiers.shift);
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab));

            let current_range = egui::TextEdit::load_state(ui.ctx(), editor_id)
                .and_then(|s| s.cursor.char_range())
                .map(|r| (r.primary.index, r.secondary.index))
                .or(buf.cursor_chars)
                .unwrap_or((0, 0));
            let new_range = indent_or_dedent(&mut buf.content, current_range, buf.indent_width, dedent);
            buf.cursor_chars = Some(new_range);
            buf.pending_jump_chars = Some(new_range);
            buf.cache = None;
        }
    }

    // Apply any pending cursor jump (from Tab, Find Next/Prev, or Go to Line)
    let pending_jump = buf.pending_jump_chars.take();
    if let Some((a, b)) = pending_jump {
        let mut te_state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        te_state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(b),
            egui::text::CCursor::new(a),
        )));
        te_state.store(ui.ctx(), editor_id);
        buf.cursor_chars = Some((a, b));
    }

    let line_count = buf.content.lines().count().max(1);
    let digits = line_count.to_string().len().max(3);
    let char_w = ui.fonts(|f| f.glyph_width(&font_id, '0')).max(6.5);
    let gutter_w = digits as f32 * char_w + 20.0;
    let syntax_name = buf.syntax_name.clone();
    let cur_cursor_idx = buf.cursor_chars.map(|(a, _)| a).unwrap_or(0);
    let (cur_line, _) = cursor_line_col(&buf.content, cur_cursor_idx);

    let bg = editor_surface_bg();

    egui::Frame::none().fill(bg).show(ui, |ui| {
        let scroll = if word_wrap {
            egui::ScrollArea::vertical()
        } else {
            egui::ScrollArea::both()
        };
        scroll
            .id_salt(("editor-scroll", buf.id))
            .auto_shrink([false, false])
            .drag_to_scroll(false)
            .show(ui, |ui| {
                crate::ui::drag_select_autoscroll(ui);
                let avail_w = ui.available_width();
                let code_w = (avail_w - gutter_w - 8.0).max(200.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    // Reserve the left gutter column (painted once TextEdit gives exact galley row Y coords)
                    let (gutter_rect, _) = ui.allocate_exact_size(
                        egui::vec2(gutter_w, ui.available_height().max(40.0)),
                        egui::Sense::hover(),
                    );
                    let gutter_bg = theme::panel();
                    ui.painter().rect_filled(gutter_rect, 0.0, gutter_bg);
                    ui.painter().line_segment(
                        [
                            egui::pos2(gutter_rect.max.x, gutter_rect.min.y),
                            egui::pos2(gutter_rect.max.x, gutter_rect.max.y),
                        ],
                        egui::Stroke::new(1.0_f32, theme::border_subtle()),
                    );

                    ui.add_space(6.0);

                    let desired_w = if word_wrap { code_w } else { f32::INFINITY };
                    let cache_slot = &mut buf.cache;
                    let syntax_for_layout = syntax_name.clone();
                    let mut layouter = |ui: &egui::Ui, string: &str, wrap_width: f32| -> Arc<egui::Galley> {
                        let key = GalleyCacheKey {
                            text_hash: hash_str(string),
                            text_len: string.len(),
                            syntax_name: syntax_for_layout.clone(),
                            is_dark,
                            wrap_bits: wrap_width.to_bits(),
                            font_bits: font_size.to_bits(),
                        };
                        if let Some(entry) = cache_slot.as_ref() {
                            if entry.key == key {
                                return Arc::clone(&entry.galley);
                            }
                        }
                        let job = build_highlighted_layout_job(
                            string,
                            &syntax_for_layout,
                            is_dark,
                            font_size,
                            wrap_width,
                        );
                        let galley = ui.fonts(|f| f.layout_job(job));
                        *cache_slot = Some(GalleyCacheEntry {
                            key,
                            galley: Arc::clone(&galley),
                        });
                        galley
                    };

                    let te = egui::TextEdit::multiline(&mut buf.content)
                        .id(editor_id)
                        .code_editor()
                        .frame(false)
                        .desired_width(desired_w)
                        .desired_rows(32)
                        .font(font_id.clone())
                        .lock_focus(true)
                        .layouter(&mut layouter);

                    let output = te.show(ui);

                    if focus_pending {
                        output.response.request_focus();
                    }
                    state.editor_focused = output.response.has_focus();

                    if let Some(range) = output.cursor_range {
                        buf.cursor_chars =
                            Some((range.primary.ccursor.index, range.secondary.ccursor.index));
                    }

                    // If Find/Goto triggered a jump, scroll cursor row into view cleanly.
                    if pending_jump.is_some() {
                        if let Some(range) = output.cursor_range {
                            let c_rect = output
                                .galley
                                .pos_from_cursor(&range.primary)
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(c_rect.expand(36.0), Some(egui::Align::Center));
                        }
                    }

                    // Highlight Find matches when Find bar is open
                    if find_open && !find_query.is_empty() {
                        let ranges =
                            find_all_char_ranges(&buf.content, &find_query, case_sensitive);
                        let match_fill = theme::warn().gamma_multiply(0.22);
                        let match_stroke = theme::warn().gamma_multiply(0.55);
                        let cur_min = buf.cursor_chars.map(|(a, b)| a.min(b));
                        for (s, e) in ranges.into_iter().take(400) {
                            let c0 = output.galley.from_ccursor(egui::text::CCursor::new(s));
                            let c1 = output.galley.from_ccursor(egui::text::CCursor::new(e));
                            let p0 = output
                                .galley
                                .pos_from_cursor(&c0)
                                .translate(output.galley_pos.to_vec2());
                            let p1 = output
                                .galley
                                .pos_from_cursor(&c1)
                                .translate(output.galley_pos.to_vec2());
                            if (p0.min.y - p1.min.y).abs() < 2.0 {
                                let rect = egui::Rect::from_min_max(
                                    p0.min,
                                    egui::pos2(p1.max.x.max(p0.min.x + 4.0), p0.max.y),
                                );
                                ui.painter().rect_filled(rect, 2.0, match_fill);
                                if cur_min == Some(s) {
                                    ui.painter().rect_stroke(
                                        rect,
                                        2.0,
                                        egui::Stroke::new(1.2_f32, match_stroke),
                                    );
                                }
                            }
                        }
                    }

                    // Pixel-aligned gutter line numbers + active line highlight using galley.rows
                    let mut ln = 1usize;
                    let mut draw_num = true;
                    let gutter_font = egui::FontId::monospace((font_size - 1.0).max(9.0));
                    let code_right = (output.galley_pos.x + output.galley.size().x + 40.0)
                        .max(gutter_rect.max.x + avail_w);

                    for row in &output.galley.rows {
                        let y_min = output.galley_pos.y + row.rect.min.y;
                        let y_max = output.galley_pos.y + row.rect.max.y;

                        if ln == cur_line {
                            ui.painter().rect_filled(
                                egui::Rect::from_min_max(
                                    egui::pos2(gutter_rect.min.x, y_min),
                                    egui::pos2(gutter_rect.max.x - 1.0, y_max),
                                ),
                                0.0,
                                theme::accent().gamma_multiply(0.10),
                            );
                            ui.painter().rect_filled(
                                egui::Rect::from_min_max(
                                    egui::pos2(output.galley_pos.x - 4.0, y_min),
                                    egui::pos2(code_right, y_max),
                                ),
                                0.0,
                                theme::accent().gamma_multiply(0.05),
                            );
                        }

                        if draw_num {
                            let color = if ln == cur_line {
                                theme::accent()
                            } else {
                                theme::dim()
                            };
                            ui.painter().text(
                                egui::pos2(gutter_rect.max.x - 10.0, (y_min + y_max) * 0.5),
                                egui::Align2::RIGHT_CENTER,
                                ln.to_string(),
                                gutter_font.clone(),
                                color,
                            );
                        }

                        draw_num = row.ends_with_newline;
                        if row.ends_with_newline {
                            ln += 1;
                        }
                    }
                });
            });
    });
}

fn show_status_bar(ui: &mut egui::Ui, state: &mut EditorState, project_dir: &Path) {
    let mut open_goto = false;
    let mut toggle_wrap = false;
    let mut cycle_indent = false;
    let mut new_syntax: Option<String> = None;

    let Some(buf) = state.active_buffer() else {
        return;
    };

    let cursor = buf.cursor_chars.unwrap_or((0, 0));
    let (line, col) = cursor_line_col(&buf.content, cursor.0);
    let sel_chars = cursor.0.abs_diff(cursor.1);
    let display_path = buf
        .path
        .as_ref()
        .map(|p| {
            p.strip_prefix(project_dir)
                .map(|r| r.display().to_string())
                .unwrap_or_else(|_| p.display().to_string())
        })
        .unwrap_or_else(|| buf.title.clone());
    let is_dirty = buf.is_dirty();
    let syntax_name = buf.syntax_name.clone();
    let indent_width = buf.indent_width;

    // Clear status toast after 4 seconds
    if let Some((_, _, at)) = &state.status_message {
        if at.elapsed().as_secs() >= 4 {
            state.status_message = None;
        }
    }

    egui::Frame::none()
        .fill(theme::panel())
        .inner_margin(egui::Margin::symmetric(10.0, 3.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 22.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    egui::ComboBox::from_id_salt("editor-syntax-select")
                        .selected_text(egui::RichText::new(&syntax_name).small())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for &name in common_syntax_choices() {
                                if ui.selectable_label(syntax_name == name, name).clicked() {
                                    new_syntax = Some(name.to_string());
                                }
                            }
                        });

                    let wrap_lbl = if state.word_wrap {
                        "Wrap: On"
                    } else {
                        "Wrap: Off"
                    };
                    if ui::ghost_button(ui, wrap_lbl).clicked() {
                        toggle_wrap = true;
                    }

                    if ui::ghost_button(ui, &format!("Spaces: {indent_width}"))
                        .on_hover_text("Toggle 2 / 4 space indent")
                        .clicked()
                    {
                        cycle_indent = true;
                    }

                    if sel_chars > 0 {
                        ui.label(
                            egui::RichText::new(format!("{sel_chars} sel"))
                                .small()
                                .color(theme::dim()),
                        );
                    }

                    if ui::ghost_button(ui, &format!("Ln {line}, Col {col}"))
                        .on_hover_text("Go to line (Ctrl+G)")
                        .clicked()
                    {
                        open_goto = true;
                    }

                    let left_w = (ui.available_width() - 4.0).max(40.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 22.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if let Some((msg, is_err, _)) = &state.status_message {
                                let col = if *is_err { theme::danger() } else { theme::ok() };
                                ui.add(
                                    egui::Label::new(egui::RichText::new(msg).small().color(col))
                                        .truncate(),
                                );
                            } else {
                                if is_dirty {
                                    ui::pill_badge(ui, "Unsaved", theme::warn());
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&display_path)
                                            .small()
                                            .color(theme::dim()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&display_path);
                            }
                        },
                    );
                },
            );
        });

    if open_goto {
        state.goto_open = true;
        state.find_open = false;
        state.focus_goto_pending = true;
    }
    if toggle_wrap {
        state.word_wrap = !state.word_wrap;
    }
    if cycle_indent {
        if let Some(buf) = state.active_buffer_mut() {
            buf.indent_width = if buf.indent_width == 2 { 4 } else { 2 };
        }
    }
    if let Some(name) = new_syntax {
        if let Some(buf) = state.active_buffer_mut() {
            buf.syntax_name = name;
            buf.cache = None;
        }
    }
}

fn editor_surface_bg() -> egui::Color32 {
    if theme::is_dark() {
        theme::bg()
    } else {
        theme::field()
    }
}

fn format_buffer_for_ai(buf: &EditorBuffer, project_dir: &Path) -> String {
    let display = buf
        .path
        .as_ref()
        .map(|p| {
            p.strip_prefix(project_dir)
                .map(|r| r.display().to_string())
                .unwrap_or_else(|_| p.display().to_string())
        })
        .unwrap_or_else(|| buf.title.clone());

    let lang = buf
        .path
        .as_ref()
        .and_then(|p| p.extension().and_then(|e| e.to_str()))
        .unwrap_or("text");

    if let Some(sel) = selected_slice(&buf.content, buf.cursor_chars) {
        if !sel.trim().is_empty() {
            return format!("In `{display}`:\n```{lang}\n{sel}\n```\n");
        }
    }

    let line = buf
        .cursor_chars
        .map(|(a, _)| cursor_line_col(&buf.content, a).0)
        .unwrap_or(1);
    let snippet: String = buf
        .content
        .lines()
        .take(120)
        .collect::<Vec<_>>()
        .join("\n");
    if snippet.trim().is_empty() {
        format!("@{display}")
    } else {
        format!("File `{display}` (around line {line}):\n```{lang}\n{snippet}\n```\n")
    }
}

fn selected_slice(text: &str, range: Option<(usize, usize)>) -> Option<String> {
    let (a, b) = range?;
    if a == b {
        return None;
    }
    let (cs, ce) = if a < b { (a, b) } else { (b, a) };
    let bs = char_to_byte_idx(text, cs);
    let be = char_to_byte_idx(text, ce);
    (bs < be).then(|| text[bs..be].to_string())
}

fn hash_str(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

pub fn detect_syntax_name(path: Option<&Path>, content: &str) -> String {
    let a = assets();
    if let Some(p) = path {
        if let Ok(Some(syntax)) = a.ps.find_syntax_for_file(p) {
            return syntax.name.clone();
        }
        if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            if let Some(syntax) = a.ps.find_syntax_by_extension(ext) {
                return syntax.name.clone();
            }
            // Extra extension aliases syntect's default bundle can miss
            let mapped = match ext.to_ascii_lowercase().as_str() {
                "tsx" | "jsx" | "mjs" | "cjs" => "JavaScript",
                "ts" | "mts" | "cts" => "TypeScript",
                "toml" => "TOML",
                _ => "",
            };
            if !mapped.is_empty() {
                if let Some(syntax) = a.ps.find_syntax_by_name(mapped) {
                    return syntax.name.clone();
                }
            }
        }
    }
    if let Some(first_line) = content.lines().next() {
        if let Some(syntax) = a.ps.find_syntax_by_first_line(first_line) {
            return syntax.name.clone();
        }
    }
    "Plain Text".to_string()
}

fn common_syntax_choices() -> &'static [&'static str] {
    &[
        "Plain Text",
        "Rust",
        "Python",
        "JavaScript",
        "TypeScript",
        "JSON",
        "YAML",
        "TOML",
        "Markdown",
        "Bourne Again Shell (bash)",
        "HTML",
        "CSS",
        "C",
        "C++",
        "Go",
        "SQL",
    ]
}

pub fn default_indent_width(path: Option<&Path>) -> usize {
    let Some(ext) = path.and_then(|p| p.extension()).and_then(|e| e.to_str()) else {
        return 4;
    };
    match ext.to_ascii_lowercase().as_str() {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "json" | "yml" | "yaml" | "html" | "htm"
        | "css" | "scss" | "md" | "svelte" | "vue" => 2,
        _ => 4,
    }
}

pub fn build_highlighted_layout_job(
    text: &str,
    syntax_name: &str,
    is_dark: bool,
    font_size: f32,
    wrap_width: f32,
) -> egui::text::LayoutJob {
    let font_id = egui::FontId::monospace(font_size);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    if text.len() > MAX_HIGHLIGHT_BYTES || syntax_name == "Plain Text" {
        job.append(text, 0.0, egui::TextFormat::simple(font_id, theme::text()));
        return job;
    }

    let a = assets();
    let syntax = a
        .ps
        .find_syntax_by_name(syntax_name)
        .unwrap_or_else(|| a.ps.find_syntax_plain_text());
    let syn_theme = pick_syntect_theme(is_dark);
    let mut h = HighlightLines::new(syntax, syn_theme);

    for line in LinesWithEndings::from(text) {
        match h.highlight_line(line, &a.ps) {
            Ok(ranges) => {
                for (style, slice) in ranges {
                    let fg = syntect_to_egui_color(style.foreground, is_dark);
                    let mut fmt = egui::TextFormat::simple(font_id.clone(), fg);
                    fmt.italics = style.font_style.contains(FontStyle::ITALIC);
                    if style.font_style.contains(FontStyle::UNDERLINE) {
                        fmt.underline = egui::Stroke::new(1.0_f32, fg);
                    }
                    job.append(slice, 0.0, fmt);
                }
            }
            Err(_) => {
                job.append(
                    line,
                    0.0,
                    egui::TextFormat::simple(font_id.clone(), theme::text()),
                );
            }
        }
    }

    job
}

fn syntect_to_egui_color(c: syntect::highlighting::Color, is_dark: bool) -> egui::Color32 {
    // Keep foreground contrast readable if a light theme returns very pale or dark-on-dark tones.
    let col = egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
    let lum = 0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32;
    if (is_dark && lum < 55.0) || (!is_dark && lum > 220.0) {
        theme::dim()
    } else {
        col
    }
}

pub fn cursor_line_col(text: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn line_col_to_char_offset(text: &str, target_line: usize, target_col: usize) -> usize {
    let target_line = target_line.max(1);
    let target_col = target_col.max(1);
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if line == target_line && (col >= target_col || ch == '\n') {
            return i;
        }
        if ch == '\n' {
            if line == target_line {
                return i;
            }
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    text.chars().count()
}

pub fn parse_line_col(raw: &str) -> Option<(usize, usize)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((l, c)) = s.split_once(':') {
        let line = l.trim().parse::<usize>().ok()?;
        let col = c.trim().parse::<usize>().unwrap_or(1);
        Some((line.max(1), col.max(1)))
    } else {
        let line = s.parse::<usize>().ok()?;
        Some((line.max(1), 1))
    }
}

pub fn char_to_byte_idx(text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

pub fn byte_to_char_idx(text: &str, byte_idx: usize) -> usize {
    let clamped = byte_idx.min(text.len());
    text[..clamped].chars().count()
}

pub fn find_all_char_ranges(
    haystack: &str,
    needle: &str,
    case_sensitive: bool,
) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if case_sensitive {
        let n_chars = needle.chars().count();
        let mut search_start = 0usize;
        while let Some(pos) = haystack[search_start..].find(needle) {
            let abs = search_start + pos;
            let cs = byte_to_char_idx(haystack, abs);
            out.push((cs, cs + n_chars));
            search_start = abs + needle.len().max(1);
        }
    } else {
        let h_chars: Vec<char> = haystack.chars().collect();
        let n_lower: Vec<String> = needle.chars().map(|c| c.to_lowercase().to_string()).collect();
        let n_len = n_lower.len();
        if n_len == 0 || h_chars.len() < n_len {
            return out;
        }
        let mut i = 0usize;
        while i + n_len <= h_chars.len() {
            let matched = (0..n_len).all(|j| {
                h_chars[i + j].to_lowercase().to_string() == n_lower[j]
            });
            if matched {
                out.push((i, i + n_len));
                i += n_len;
            } else {
                i += 1;
            }
        }
    }
    out
}

pub fn replace_all_text(haystack: &str, needle: &str, replacement: &str, case_sensitive: bool) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let ranges = find_all_char_ranges(haystack, needle, case_sensitive);
    if ranges.is_empty() {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut last_byte = 0usize;
    for (cs, ce) in ranges {
        let bs = char_to_byte_idx(haystack, cs);
        let be = char_to_byte_idx(haystack, ce);
        out.push_str(&haystack[last_byte..bs]);
        out.push_str(replacement);
        last_byte = be;
    }
    out.push_str(&haystack[last_byte..]);
    out
}

/// Inserts or removes `indent_width` spaces for single-cursor Tab or multi-line selection.
/// Returns the updated `(primary, secondary)` character cursor range.
pub fn indent_or_dedent(
    content: &mut String,
    range: (usize, usize),
    indent_width: usize,
    dedent: bool,
) -> (usize, usize) {
    let indent_width = indent_width.max(1);
    let (a, b) = range;
    let (cs, ce) = if a <= b { (a, b) } else { (b, a) };

    if !dedent && cs == ce {
        let byte_pos = char_to_byte_idx(content, cs);
        let spaces = " ".repeat(indent_width);
        content.insert_str(byte_pos, &spaces);
        let next = cs + indent_width;
        return (next, next);
    }

    // Multi-line or dedent: apply to every covered line
    let bs = char_to_byte_idx(content, cs);
    let be = char_to_byte_idx(content, ce);
    let line_start_byte = content[..bs].rfind('\n').map(|i| i + 1).unwrap_or(0);
    // Avoid indenting a trailing line if selection ends right at its start after newline.
    let effective_be = if be > bs && content[..be].ends_with('\n') {
        be - 1
    } else {
        be
    };
    let line_end_byte = content[effective_be..]
        .find('\n')
        .map(|rel| effective_be + rel)
        .unwrap_or(content.len());

    let slice = content[line_start_byte..line_end_byte].to_string();
    let mut updated_lines = Vec::new();
    let mut delta_total: isize = 0;
    let mut delta_first: isize = 0;

    for (idx, line) in slice.split('\n').enumerate() {
        if dedent {
            let removable = line
                .chars()
                .take(indent_width)
                .take_while(|&c| c == ' ')
                .count();
            let rest = if removable == 0 && line.starts_with('\t') {
                delta_total -= 1;
                if idx == 0 {
                    delta_first = -1;
                }
                &line[1..]
            } else {
                delta_total -= removable as isize;
                if idx == 0 {
                    delta_first = -(removable as isize);
                }
                &line[removable..]
            };
            updated_lines.push(rest.to_string());
        } else {
            delta_total += indent_width as isize;
            if idx == 0 {
                delta_first = indent_width as isize;
            }
            updated_lines.push(format!("{}{line}", " ".repeat(indent_width)));
        }
    }

    let replaced = updated_lines.join("\n");
    content.replace_range(line_start_byte..line_end_byte, &replaced);

    let line_start_char = byte_to_char_idx(content, line_start_byte);
    let new_a = if a <= cs {
        (a as isize + delta_first).max(line_start_char as isize) as usize
    } else {
        (a as isize + delta_total).max(line_start_char as isize) as usize
    };
    let new_b = if b <= cs {
        (b as isize + delta_first).max(line_start_char as isize) as usize
    } else {
        (b as isize + delta_total).max(line_start_char as isize) as usize
    };
    (new_a, new_b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indent_and_dedent_work_for_single_and_multiline() {
        let mut s = "let x = 1;".to_string();
        let next = indent_or_dedent(&mut s, (4, 4), 4, false);
        assert_eq!(s, "let     x = 1;");
        assert_eq!(next, (8, 8));

        let mut ml = "fn a() {\nline1\nline2\n}".to_string();
        let res = indent_or_dedent(&mut ml, (9, 20), 2, false);
        assert_eq!(ml, "fn a() {\n  line1\n  line2\n}");
        assert_eq!(res, (11, 24));

        let back = indent_or_dedent(&mut ml, res, 2, true);
        assert_eq!(ml, "fn a() {\nline1\nline2\n}");
        assert_eq!(back, (9, 20));
    }

    #[test]
    fn find_and_replace_handles_case_sensitivity_and_utf8() {
        let text = "Café Alpha\ncafe alpha";
        let ins = find_all_char_ranges(text, "alpha", false);
        assert_eq!(ins, vec![(5, 10), (16, 21)]);

        let sens = find_all_char_ranges(text, "Alpha", true);
        assert_eq!(sens, vec![(5, 10)]);

        let replaced = replace_all_text(text, "alpha", "beta", false);
        assert_eq!(replaced, "Café beta\ncafe beta");
    }

    #[test]
    fn line_col_and_char_offset_roundtrip() {
        let text = "first\nsecond line\nthird";
        assert_eq!(cursor_line_col(text, 8), (2, 3));
        assert_eq!(line_col_to_char_offset(text, 2, 3), 8);
        assert_eq!(parse_line_col("14:7"), Some((14, 7)));
        assert_eq!(parse_line_col("5"), Some((5, 1)));
    }

    #[test]
    fn syntect_highlights_rust_and_python_without_panicking() {
        let rust_job = build_highlighted_layout_job(
            "fn main() {\n    println!(\"hi\");\n}\n",
            "Rust",
            true,
            13.0,
            600.0,
        );
        assert!(!rust_job.sections.is_empty());

        let py_job = build_highlighted_layout_job(
            "def f(x):\n    return x + 1\n",
            "Python",
            false,
            13.0,
            600.0,
        );
        assert!(!py_job.sections.is_empty());
    }

    #[test]
    fn open_save_and_disk_reload_behavior() {
        let dir = std::env::temp_dir().join(format!(
            "aura-editor-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.rs");
        std::fs::write(&file, "fn one() {}\n").unwrap();

        let mut ed = EditorState::default();
        ed.open_file(&file).unwrap();
        assert_eq!(ed.buffers.len(), 1);
        assert!(!ed.buffers[0].is_dirty());
        assert_eq!(ed.buffers[0].syntax_name, "Rust");

        ed.buffers[0].content.push_str("// edited\n");
        assert!(ed.buffers[0].is_dirty());
        let saved = ed.save_active_known().unwrap();
        assert_eq!(saved, file.canonicalize().unwrap());
        assert!(!ed.buffers[0].is_dirty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
