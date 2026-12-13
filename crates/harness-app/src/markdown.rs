//! Markdown rendering via `egui_commonmark`.
//!
//! Code blocks render syntax-highlighted (syntect) with a built-in copy
//! button, which is what the "rich markdown" requirement asks for.

use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

/// Render `text` as CommonMark into `ui`, reusing `cache` across frames.
pub fn show(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str) {
    let mut clip = ui.clip_rect();
    clip.max.x = clip.max.x.min(ui.available_rect_before_wrap().max.x);
    ui.scope(|ui| {
        ui.set_clip_rect(clip);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        CommonMarkViewer::new().show(ui, cache, text);
    });
}
