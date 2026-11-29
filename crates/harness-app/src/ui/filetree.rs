//! File browser panel for the right-hand side of the harness UI.
//!
//! Fully interactive: expand/collapse, hop into folders, filter, click to
//! attach a file, copy a path, open a file/folder externally, rename, create
//! files and folders, and delete. The tree grows downward (one row per line)
//! so deep folders never push sideways.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileTreeAction {
    OpenInEditor(PathBuf),
    MentionInChat(PathBuf),
    OpenTerminal(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct FileTreeState {
    pub root: PathBuf,
    pub current: PathBuf,
    pub filter: String,
    pub expanded: std::collections::BTreeSet<PathBuf>,
    pub max_depth: usize,

    /// Inline editors: (path, new name).
    pub editing: Option<(PathBuf, String)>,
    /// Inline creator: (parent dir, new name, is_dir).
    pub creating: Option<(PathBuf, String, bool)>,
    /// Inline delete confirmation.
    pub deleting: Option<PathBuf>,
    /// Last filesystem error, shown under the tree.
    pub error: Option<String>,
    /// Set when the user points the root at the current folder; the app
    /// persists it and the Preview tab re-scans against it.
    pub root_changed: bool,
    /// List dotfiles and heavy folders too (target, node_modules). Build
    /// outputs (dist, build) are always listed either way.
    pub show_hidden: bool,
}

impl FileTreeState {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let r: PathBuf = root.into();
        Self {
            root: r.clone(),
            current: r,
            filter: String::new(),
            expanded: std::collections::BTreeSet::new(),
            max_depth: 6,
            editing: None,
            creating: None,
            deleting: None,
            error: None,
            root_changed: false,
            show_hidden: false,
        }
    }

    /// Restore the persisted hidden-files preference.
    pub fn with_hidden(mut self, show_hidden: bool) -> Self {
        self.show_hidden = show_hidden;
        self
    }

    fn base(&self) -> PathBuf {
        if self.current.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.current.clone()
        }
    }

    fn fail(&mut self, what: &str, path: &Path, e: std::io::Error) {
        self.error = Some(format!("{what} {}: {e}", path.display()));
    }

    fn copy_path(&mut self, ui: &egui::Ui, path: &Path) {
        ui.ctx().copy_text(path.display().to_string());
        self.error = None;
    }

    fn open_externally(path: &Path) -> Result<(), std::io::Error> {
        std::process::Command::new("xdg-open")
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
    }

    /// Returns an action for the workspace (open in editor, mention in chat, open terminal).
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<FileTreeAction> {
        let mut action: Option<FileTreeAction> = None;
        if self.current.as_os_str().is_empty() {
            self.current = self.root.clone();
        }
        if self.root.as_os_str().is_empty() {
            self.root = PathBuf::from(".");
            self.current = self.root.clone();
        }
        let _ = self.base();

        egui::Frame::none()
            .fill(crate::theme::card())
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::border_subtle()))
            .rounding(egui::Rounding::same(7.0))
            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("PATH")
                            .color(crate::theme::faint())
                            .strong()
                            .size(10.0),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(self.current.display().to_string())
                                .color(crate::theme::text_secondary())
                                .monospace()
                                .size(11.2),
                        )
                        .truncate(),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if crate::ui::ghost_button(ui, "Root")
                        .on_hover_text("Go to workspace root")
                        .clicked()
                        && self.current != self.root
                    {
                        self.current = self.root.clone();
                        self.expanded.clear();
                    }
                    if self.current != self.root {
                        if let Some(parent) = self.current.parent() {
                            if crate::ui::ghost_button(ui, "↑ Up")
                                .on_hover_text("One level up")
                                .clicked()
                            {
                                self.current = parent.to_path_buf();
                                self.expanded.clear();
                            }
                        }
                    }
                    if crate::ui::ghost_button(ui, "+ File")
                        .on_hover_text("Create a file here")
                        .clicked()
                    {
                        self.creating = Some((self.current.clone(), String::new(), false));
                    }
                    if crate::ui::ghost_button(ui, "+ Dir")
                        .on_hover_text("Create a folder here")
                        .clicked()
                    {
                        self.creating = Some((self.current.clone(), String::new(), true));
                    }
                    if self.current != self.root
                        && crate::ui::clickable_pill(
                            ui,
                            "Set root",
                            crate::theme::accent(),
                            false,
                        )
                        .on_hover_text(
                            "Make this folder the project root — the Preview tab looks here for a build",
                        )
                        .clicked()
                    {
                        self.root = self.current.clone();
                        self.root_changed = true;
                        self.expanded.clear();
                    }
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    crate::ui::text_edit(
                        ui,
                        &mut self.filter,
                        crate::ui::TextEditSpec::singleline()
                            .hint("Filter files by name or path…")
                            .width((ui.available_width() - 82.0).max(110.0)),
                    );
                    if crate::ui::clickable_pill(
                        ui,
                        if self.show_hidden {
                            "Hidden: on"
                        } else {
                            "Hidden: off"
                        },
                        crate::theme::dim(),
                        self.show_hidden,
                    )
                    .on_hover_text("Also list dotfiles and heavy folders (target, node_modules)")
                    .clicked()
                    {
                        self.show_hidden = !self.show_hidden;
                        self.expanded.clear();
                    }
                });
            });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 1.5;

        self.show_dir(
            ui,
            self.current.clone(),
            0,
            &self.filter.to_lowercase(),
            &mut action,
        );
        self.show_editors(ui);

        if let Some(err) = &self.error {
            ui.colored_label(crate::theme::danger(), err);
        }
        action
    }

    fn show_dir(
        &mut self,
        ui: &mut egui::Ui,
        dir: PathBuf,
        depth: usize,
        filter: &str,
        action: &mut Option<FileTreeAction>,
    ) {
        if depth > self.max_depth {
            return;
        }
        let entries = list_dir(&dir, self.show_hidden);

        for (p, is_dir) in entries {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !filter.is_empty() {
                let haystack = p.to_string_lossy().to_lowercase();
                if !haystack.contains(filter) {
                    if is_dir {
                        self.show_dir(ui, p, depth + 1, filter, action);
                    }
                    continue;
                }
            }

            // Clean hover-interactive row; right-click or hover reveals actions without
            // painting a permanent column of boxed buttons down the edge.
            let row_w = ui.available_width();
            let row_h = 24.0;
            let row_id = ui.make_persistent_id(("ft-row", p.as_path()));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::hover());
            let hovered = ui.rect_contains_pointer(rect);
            let actions_w = if hovered {
                if is_dir { 62.0 } else { 64.0 }
            } else {
                0.0
            };
            let main_rect = egui::Rect::from_min_max(
                rect.min,
                egui::pos2((rect.right() - actions_w).max(rect.left() + 24.0), rect.bottom()),
            );
            let main_resp = ui
                .interact(main_rect, row_id.with("main"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if is_dir {
                    format!("{}\nClick to expand/collapse · right-click for actions", p.display())
                } else {
                    format!(
                        "{}\nClick to open in Code Editor · hover @ to mention · right-click for actions",
                        p.display()
                    )
                });

            if ui.is_rect_visible(rect) {
                if hovered {
                    ui.painter()
                        .rect_filled(rect, egui::Rounding::same(5.0), crate::theme::card());
                }
                let indent = 6.0 + (depth as f32) * 13.0;
                let clip = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + indent, rect.top()),
                    egui::pos2(
                        (rect.right() - actions_w - 4.0).max(rect.left() + indent),
                        rect.bottom(),
                    ),
                );
                if is_dir {
                    let expanded = self.expanded.contains(&p);
                    let icon = if expanded { "▾" } else { "▸" };
                    ui.painter().with_clip_rect(clip).text(
                        egui::pos2(rect.left() + indent, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        format!("{icon}  {name}"),
                        egui::FontId::proportional(12.3),
                        crate::theme::accent(),
                    );
                } else {
                    ui.painter().with_clip_rect(clip).text(
                        egui::pos2(rect.left() + indent + 11.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &name,
                        egui::FontId::proportional(12.3),
                        if hovered {
                            crate::theme::text()
                        } else {
                            crate::theme::text_secondary()
                        },
                    );
                }
            }

            if hovered {
                let copy_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - 38.0, rect.center().y - 9.0),
                    egui::vec2(34.0, 18.0),
                );
                let copy_resp = ui
                    .interact(copy_rect, row_id.with("copy"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Copy full path to clipboard");
                if ui.is_rect_visible(rect) {
                    if copy_resp.hovered() {
                        ui.painter().rect_filled(
                            copy_rect,
                            egui::Rounding::same(4.0),
                            crate::theme::bubble(),
                        );
                    }
                    ui.painter().text(
                        copy_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "copy",
                        egui::FontId::proportional(10.5),
                        if copy_resp.hovered() {
                            crate::theme::accent()
                        } else {
                            crate::theme::dim()
                        },
                    );
                }
                if copy_resp.clicked() {
                    self.copy_path(ui, &p);
                }

                if is_dir {
                    let in_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 60.0, rect.center().y - 9.0),
                        egui::vec2(20.0, 18.0),
                    );
                    let in_resp = ui
                        .interact(in_rect, row_id.with("in"), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Hop into folder");
                    if ui.is_rect_visible(rect) {
                        if in_resp.hovered() {
                            ui.painter().rect_filled(
                                in_rect,
                                egui::Rounding::same(4.0),
                                crate::theme::bubble(),
                            );
                        }
                        ui.painter().text(
                            in_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "↳",
                            egui::FontId::proportional(11.5),
                            if in_resp.hovered() {
                                crate::theme::accent()
                            } else {
                                crate::theme::dim()
                            },
                        );
                    }
                    if in_resp.clicked() {
                        self.current = p.clone();
                        self.expanded.clear();
                    }
                } else {
                    let mention_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 62.0, rect.center().y - 9.0),
                        egui::vec2(20.0, 18.0),
                    );
                    let mention_resp = ui
                        .interact(mention_rect, row_id.with("mention"), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Insert @path in chat composer");
                    if ui.is_rect_visible(rect) {
                        if mention_resp.hovered() {
                            ui.painter().rect_filled(
                                mention_rect,
                                egui::Rounding::same(4.0),
                                crate::theme::bubble(),
                            );
                        }
                        ui.painter().text(
                            mention_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "@",
                            egui::FontId::proportional(11.0),
                            if mention_resp.hovered() {
                                crate::theme::accent()
                            } else {
                                crate::theme::dim()
                            },
                        );
                    }
                    if mention_resp.clicked() {
                        *action = Some(FileTreeAction::MentionInChat(p.clone()));
                    }
                }
            }

            if main_resp.clicked() {
                if is_dir {
                    if self.expanded.contains(&p) {
                        self.expanded.remove(&p);
                    } else {
                        self.expanded.insert(p.clone());
                    }
                } else {
                    *action = Some(FileTreeAction::OpenInEditor(p.clone()));
                }
            }

            main_resp.context_menu(|ui| {
                ui.small("Actions");
                if !is_dir {
                    if ui.button("Open in Code Editor").clicked() {
                        *action = Some(FileTreeAction::OpenInEditor(p.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Insert @path in chat").clicked() {
                        *action = Some(FileTreeAction::MentionInChat(p.clone()));
                        ui.close_menu();
                    }
                }
                let term_dir = if is_dir {
                    p.clone()
                } else {
                    p.parent().unwrap_or(&p).to_path_buf()
                };
                if ui.button("Open in terminal").clicked() {
                    *action = Some(FileTreeAction::OpenTerminal(term_dir));
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Copy path").clicked() {
                    self.copy_path(ui, &p);
                    ui.close_menu();
                }
                if ui.button("Open externally").clicked() {
                    if let Err(e) = Self::open_externally(&p) {
                        self.fail("open", &p, e);
                    }
                    ui.close_menu();
                }
                if ui.button("Open containing folder").clicked() {
                    let dir = p.parent().unwrap_or(&p);
                    if let Err(e) = Self::open_externally(dir) {
                        self.fail("open", dir, e);
                    }
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Rename…").clicked() {
                    self.editing = Some((p.clone(), name.clone()));
                    ui.close_menu();
                }
                if is_dir {
                    if ui.button("Hop into folder").clicked() {
                        self.current = p.clone();
                        self.expanded.clear();
                        ui.close_menu();
                    }
                    if ui.button("New file here").clicked() {
                        self.creating = Some((p.clone(), String::new(), false));
                        ui.close_menu();
                    }
                    if ui.button("New folder here").clicked() {
                        self.creating = Some((p.clone(), String::new(), true));
                        ui.close_menu();
                    }
                }
                ui.separator();
                if ui
                    .button(egui::RichText::new("Delete…").color(crate::theme::danger()))
                    .clicked()
                {
                    self.deleting = Some(p.clone());
                    ui.close_menu();
                }
            });

            if is_dir && self.expanded.contains(&p) {
                self.show_dir(ui, p, depth + 1, filter, action);
            }
        }
    }

    /// Inline rename / create / delete rows, drawn under the tree.
    fn show_editors(&mut self, ui: &mut egui::Ui) {
        if let Some((path, name)) = self.editing.take() {
            ui.horizontal(|ui| {
                ui.small("Rename:");
                let mut draft = name.clone();
                let resp =
                    crate::ui::text_edit(ui, &mut draft, crate::ui::TextEditSpec::singleline());
                resp.request_focus();
                if ui.small_button("save").clicked()
                    || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.rename(&path, &draft);
                    self.editing = None;
                }
                if ui.small_button("cancel").clicked() {
                    self.editing = None;
                }
            });
        }

        if let Some((parent, name, is_dir)) = self.creating.take() {
            let mut draft = name.clone();
            ui.horizontal(|ui| {
                ui.small(if is_dir { "New folder:" } else { "New file:" });
                let resp =
                    crate::ui::text_edit(ui, &mut draft, crate::ui::TextEditSpec::singleline());
                resp.request_focus();
                if ui.small_button("create").clicked()
                    || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.create(&parent, &draft, is_dir);
                    self.creating = None;
                }
                if ui.small_button("cancel").clicked() {
                    self.creating = None;
                }
            });
        }

        if let Some(path) = self.deleting.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(
                    crate::theme::danger(),
                    format!("Delete {}?", path.display()),
                );
                if ui.small_button("delete").clicked() {
                    self.delete(&path);
                    self.deleting = None;
                }
                if ui.small_button("cancel").clicked() {
                    self.deleting = None;
                }
            });
        }
    }

    fn rename(&mut self, path: &Path, new_name: &str) {
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name.contains('/') {
            self.error = Some("rename needs a plain name (no slashes)".into());
            return;
        }
        let target = path.with_file_name(new_name);
        match fs::rename(path, &target) {
            Ok(()) => {
                self.expanded.remove(path);
                self.error = None;
            }
            Err(e) => self.fail("rename", path, e),
        }
    }

    fn create(&mut self, parent: &Path, name: &str, is_dir: bool) {
        let name = name.trim();
        if name.is_empty() || name.contains('/') {
            self.error = Some("new name needs to be a plain name (no slashes)".into());
            return;
        }
        let target = parent.join(name);
        let res = if is_dir {
            fs::create_dir(&target)
        } else {
            fs::File::create(&target).map(|_| ())
        };
        match res {
            Ok(()) => self.error = None,
            Err(e) => self.fail("create", &target, e),
        }
    }

    fn delete(&mut self, path: &Path) {
        let res = if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match res {
            Ok(()) => {
                self.expanded.remove(path);
                self.error = None;
            }
            Err(e) => self.fail("delete", path, e),
        }
    }
}

fn should_skip(name: &str, show_hidden: bool) -> bool {
    if show_hidden {
        return false;
    }
    // `dist` and `build` are build outputs: the artifacts this workstation
    // previews. Hiding them would hide exactly what the user came for.
    name.starts_with('.') || name == "target" || name == "node_modules"
}

/// One level of `dir` as (path, is_dir): noise skipped, folders first.
pub fn list_dir(dir: &Path, show_hidden: bool) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    if let Ok(it) = fs::read_dir(dir) {
        for e in it.flatten() {
            let p = e.path();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if should_skip(&name, show_hidden) {
                continue;
            }
            out.push((p.clone(), p.is_dir()));
        }
    }
    out.sort_by(|a, b| match (a.1, b.1) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.0.cmp(&b.0),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_dir_skips_noise() {
        let tmp = std::env::temp_dir().join("filetree-test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::create_dir(&tmp.join("src")).unwrap();
        std::fs::write(&tmp.join("src/main.rs"), "").unwrap();
        std::fs::create_dir(&tmp.join(".git")).unwrap();
        std::fs::create_dir(&tmp.join("target")).unwrap();
        // Build outputs are artifacts, so they must never be skipped.
        std::fs::create_dir(&tmp.join("dist")).unwrap();
        std::fs::create_dir(&tmp.join("build")).unwrap();
        let listed = list_dir(&tmp, false);
        assert!(listed.iter().any(|(p, _)| p.ends_with("src")));
        assert!(listed.iter().any(|(p, _)| p.ends_with("dist")));
        assert!(listed.iter().any(|(p, _)| p.ends_with("build")));
        assert!(!listed.iter().any(|(p, _)| p.ends_with(".git")));
        assert!(!listed.iter().any(|(p, _)| p.ends_with("target")));
        // Hidden mode lists everything, so no entry is ever unreachable.
        let all = list_dir(&tmp, true);
        assert!(all.iter().any(|(p, _)| p.ends_with(".git")));
        assert!(all.iter().any(|(p, _)| p.ends_with("target")));
        assert!(all.len() > listed.len());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn create_rename_and_delete_roundtrip() {
        let tmp = std::env::temp_dir().join("filetree-ops-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let mut st = FileTreeState::new(&tmp);

        st.create(&tmp, "notes.md", false);
        let file = tmp.join("notes.md");
        assert!(file.exists(), "create failed: {:?}", st.error);

        st.rename(&file, "readme.md");
        let renamed = tmp.join("readme.md");
        assert!(renamed.exists() && !file.exists(), "rename failed");

        st.delete(&renamed);
        assert!(!renamed.exists(), "delete failed");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_path_traversal_names() {
        let tmp = std::env::temp_dir().join("filetree-guard-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let mut st = FileTreeState::new(&tmp);
        st.create(&tmp, "../evil", false);
        assert!(st.error.is_some(), "slash names must be refused");
        st.rename(&tmp, "..");
        assert!(st.error.is_some(), "dot-dot names must be refused");
        let _ = fs::remove_dir_all(&tmp);
    }
}
