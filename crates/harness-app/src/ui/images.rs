//! Built-In Image Generation & Editing Studio (`View::Images`).
//!
//! Routes text-to-image (`generate_image`) and image-to-image editing
//! (`edit_image`) across zero-cost local SDXS-512 (`127.0.0.1:8190`),
//! Gemini Image, OpenAI gpt-image-1, and custom OpenAI-compatible endpoints,
//! with a cached TextureHandle lightbox, thumbnail gallery, and 1-click
//! Attach-to-chat / Edit-this / Set-as-wallpaper actions.

use crate::theme;
use crate::ui::{self, TextEditSpec};
use egui::{Align, Color32, ColorImage, Context, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use harness_core::images::{GeneratedImageRecord, ImageBackend, ImageRequest};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageStudioMode {
    #[default]
    Generate,
    Edit,
}

#[derive(Default)]
pub struct ImageStudioState {
    pub records: Vec<GeneratedImageRecord>,
    pub selected_path: Option<PathBuf>,
    pub textures: HashMap<PathBuf, TextureHandle>,
    pub mode: ImageStudioMode,
    pub backend_idx: u8,
    pub custom_url: String,
    pub custom_model: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub strength: f32,
    pub source_path: String,
    pub generating: bool,
    pub local_sdxs_online: Option<bool>,
    pub service_busy: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl ImageStudioState {
    pub fn ensure_defaults(&mut self) {
        if self.width == 0 {
            self.width = 512;
        }
        if self.height == 0 {
            self.height = 512;
        }
        if self.strength <= 0.01 {
            self.strength = 0.65;
        }
        if self.custom_url.is_empty() {
            self.custom_url = "http://127.0.0.1:8190/v1".into();
        }
    }

    pub fn reload(&mut self) {
        self.ensure_defaults();
        self.records = harness_core::images::list_generated_images();
        if let Some(sel) = self.selected_path.as_ref() {
            if self.records.iter().any(|r| &r.path == sel) {
                return;
            }
        }
        self.selected_path = self.records.first().map(|r| r.path.clone());
    }

    pub fn current_backend(&self) -> ImageBackend {
        match self.backend_idx {
            1 => ImageBackend::GeminiImage,
            2 => ImageBackend::OpenAiImage,
            3 => ImageBackend::CustomEndpoint {
                url: self.custom_url.clone(),
                model: self.custom_model.clone(),
            },
            _ => ImageBackend::LocalSdxs,
        }
    }

    pub fn build_request(&self) -> ImageRequest {
        let src = if self.mode == ImageStudioMode::Edit && !self.source_path.trim().is_empty() {
            Some(PathBuf::from(self.source_path.trim()))
        } else {
            None
        };
        ImageRequest {
            prompt: self.prompt.clone(),
            negative_prompt: self.negative_prompt.clone(),
            width: self.width.max(128),
            height: self.height.max(128),
            strength: self.strength.clamp(0.1, 0.95),
            source_image: src,
            backend: self.current_backend(),
        }
    }

    pub fn texture_for(&mut self, ctx: &Context, path: &Path) -> Option<TextureHandle> {
        if let Some(tex) = self.textures.get(path) {
            return Some(tex.clone());
        }
        let bytes = std::fs::read(path).ok()?;
        let dyn_img = image::load_from_memory(&bytes).ok()?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let handle = ctx.load_texture(
            format!("img-studio:{}", path.display()),
            color_img,
            TextureOptions::LINEAR,
        );
        self.textures.insert(path.to_path_buf(), handle.clone());
        Some(handle)
    }
}

#[derive(Debug, Clone)]
pub enum ImageStudioAction {
    Reload,
    ProbeLocalSdxs,
    ControlLocalSdxs(bool),
    PickSourceFile,
    Generate(ImageRequest),
    AttachToChat(PathBuf),
    SetAsWallpaper(PathBuf),
    Delete(PathBuf),
}

pub fn show(ui: &mut Ui, state: &mut ImageStudioState) -> Option<ImageStudioAction> {
    state.ensure_defaults();
    let mut action: Option<ImageStudioAction> = None;
    let avail = ui.available_size();
    let left_w = 304.0_f32.min((avail.x * 0.38).max(240.0));
    let right_w = (avail.x - left_w - 14.0).max(280.0);
    let body_h = (avail.y - 8.0).max(260.0);
    let ctx = ui.ctx().clone();

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;

        // ── Left Column: Generator & Editor Controls ──────────────────────────
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("img-studio-controls-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("IMAGE STUDIO")
                                    .color(theme::faint())
                                    .strong()
                                    .size(10.5),
                            );
                            pill(
                                ui,
                                &format!("{} saved", state.records.len()),
                                theme::quad_colors()[0],
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("↻").color(theme::dim()).size(13.0),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Reload gallery & probe local SDXS")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = Some(ImageStudioAction::Reload);
                                }
                            });
                        });

                        ui.add_space(8.0);

                        // Local SDXS-512 service card
                        Frame::none()
                            .fill(theme::card())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(10.0, 8.0))
                            .show(ui, |ui| {
                                ui.set_width((left_w - 24.0).max(200.0));
                                ui.horizontal_wrapped(|ui| {
                                    let (dot_col, lbl) = match state.local_sdxs_online {
                                        Some(true) => (theme::ok(), "● SDXS :8190 online"),
                                        Some(false) => (theme::dim(), "○ SDXS :8190 stopped"),
                                        None => (theme::dim(), "○ SDXS :8190 (local CPU)"),
                                    };
                                    ui.label(RichText::new(lbl).color(dot_col).strong().size(11.2));
                                    let start_lbl = if state.local_sdxs_online == Some(true) {
                                        "Stop"
                                    } else {
                                        "Start"
                                    };
                                    if ui
                                        .add_enabled(
                                            !state.service_busy,
                                            egui::Button::new(
                                                RichText::new(if state.service_busy {
                                                    "…"
                                                } else {
                                                    start_lbl
                                                })
                                                .color(theme::text())
                                                .size(10.8),
                                            )
                                            .fill(theme::card_elevated())
                                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                            .rounding(Rounding::same(5.0)),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        let want_start = state.local_sdxs_online != Some(true);
                                        action = Some(ImageStudioAction::ControlLocalSdxs(want_start));
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Ping").color(theme::dim()).size(10.8),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = Some(ImageStudioAction::ProbeLocalSdxs);
                                    }
                                });
                            });

                        ui.add_space(10.0);

                        // Mode tabs: Generate vs Edit
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let half = ((left_w - 10.0) * 0.5).max(95.0);
                            for (mode, lbl) in [
                                (ImageStudioMode::Generate, "Generate"),
                                (ImageStudioMode::Edit, "Edit (img2img)"),
                            ] {
                                let active = state.mode == mode;
                                let fill = if active {
                                    theme::card_elevated()
                                } else {
                                    theme::panel()
                                };
                                let stroke = if active {
                                    theme::accent()
                                } else {
                                    theme::border_subtle()
                                };
                                let fg = if active {
                                    theme::accent()
                                } else {
                                    theme::text_secondary()
                                };
                                if ui
                                    .add_sized(
                                        Vec2::new(half, 28.0),
                                        egui::Button::new(RichText::new(lbl).color(fg).strong().size(11.8))
                                            .fill(fill)
                                            .stroke(Stroke::new(1.0_f32, stroke))
                                            .rounding(Rounding::same(6.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    state.mode = mode;
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // Backend selector
                        field_label(ui, "Backend");
                        ui.horizontal_wrapped(|ui| {
                            for (idx, lbl) in [
                                (0u8, "Local SDXS-512"),
                                (1, "Gemini Image"),
                                (2, "OpenAI"),
                                (3, "Custom"),
                            ] {
                                if ui.selectable_label(state.backend_idx == idx, lbl).clicked() {
                                    state.backend_idx = idx;
                                }
                            }
                        });

                        if state.backend_idx == 3 {
                            ui.add_space(6.0);
                            field_label(ui, "Endpoint URL");
                            let _ = ui::text_edit(
                                ui,
                                &mut state.custom_url,
                                TextEditSpec::singleline()
                                    .hint("http://127.0.0.1:8190/v1")
                                    .code(),
                            );
                            ui.add_space(4.0);
                            field_label(ui, "Model ID (optional)");
                            let _ = ui::text_edit(
                                ui,
                                &mut state.custom_model,
                                TextEditSpec::singleline().hint("stable-diffusion").code(),
                            );
                        }

                        if state.mode == ImageStudioMode::Edit {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Source Image")
                                        .color(theme::dim())
                                        .size(11.0)
                                        .strong(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Browse…")
                                                    .color(theme::quad_colors()[0])
                                                    .size(11.0),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = Some(ImageStudioAction::PickSourceFile);
                                    }
                                });
                            });
                            let _ = ui::text_edit(
                                ui,
                                &mut state.source_path,
                                TextEditSpec::singleline()
                                    .hint("/path/to/source.png (or click Edit on any gallery item)")
                                    .code(),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Edit strength: {:.2}", state.strength))
                                        .color(theme::dim())
                                        .size(11.0),
                                );
                                ui.add(egui::Slider::new(&mut state.strength, 0.15..=0.95).show_value(false));
                            });
                        }

                        ui.add_space(10.0);
                        field_label(
                            ui,
                            if state.mode == ImageStudioMode::Edit {
                                "Edit Instruction"
                            } else {
                                "Prompt"
                            },
                        );
                        let _ = ui::text_edit(
                            ui,
                            &mut state.prompt,
                            TextEditSpec::multiline()
                                .hint("Minimalist dark obsidian workspace emblem, subtle gold rim light, editorial studio lighting…")
                                .rows(4),
                        );

                        if state.backend_idx == 0 {
                            ui.add_space(6.0);
                            field_label(ui, "Negative Prompt (optional)");
                            let _ = ui::text_edit(
                                ui,
                                &mut state.negative_prompt,
                                TextEditSpec::singleline().hint("blurry, text, watermark, distorted"),
                            );
                        }

                        ui.add_space(10.0);
                        field_label(ui, "Canvas Size");
                        ui.horizontal_wrapped(|ui| {
                            for (w, h, lbl) in [
                                (512, 512, "512×512"),
                                (768, 768, "768×768"),
                                (1024, 1024, "1024×1024"),
                                (1024, 576, "16:9"),
                            ] {
                                let sel = state.width == w && state.height == h;
                                if ui.selectable_label(sel, lbl).clicked() {
                                    state.width = w;
                                    state.height = h;
                                }
                            }
                        });

                        ui.add_space(12.0);
                        let can_run = !state.generating
                            && !state.prompt.trim().is_empty()
                            && (state.mode == ImageStudioMode::Generate
                                || !state.source_path.trim().is_empty());
                        let run_lbl = if state.generating {
                            "Generating…"
                        } else if state.mode == ImageStudioMode::Edit {
                            "Apply image edit"
                        } else {
                            "Generate image"
                        };
                        if ui
                            .add_enabled(
                                can_run,
                                egui::Button::new(
                                    RichText::new(run_lbl)
                                        .color(theme::on_accent())
                                        .strong()
                                        .size(12.8),
                                )
                                .fill(theme::accent())
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(7.0))
                                .min_size(Vec2::new((left_w - 8.0).max(200.0), 34.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(ImageStudioAction::Generate(state.build_request()));
                        }

                        if state.generating {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(13.0).color(theme::accent()));
                                ui.label(
                                    RichText::new("Rendering image in background…")
                                        .color(theme::dim())
                                        .size(11.5),
                                );
                            });
                        }
                        if let Some(err) = &state.error {
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("! {err}")).color(theme::danger()).size(11.5),
                                )
                                .wrap(),
                            );
                        } else if let Some(msg) = &state.notice {
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("✓ {msg}")).color(theme::ok()).size(11.5),
                                )
                                .wrap(),
                            );
                        }
                    });
            },
        );

        // ── Right Column: Lightbox Preview + Thumbnail Gallery ────────────────
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, body_h),
            Layout::top_down(Align::Min),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("img-studio-gallery-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let card_inner_w = (right_w - 28.0).max(240.0);
                        let selected_rec = state
                            .selected_path
                            .as_ref()
                            .and_then(|p| state.records.iter().find(|r| &r.path == p))
                            .cloned();

                        if let Some(rec) = selected_rec {
                            // Lightbox Card
                            Frame::none()
                                .fill(theme::card())
                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::same(14.0))
                                .show(ui, |ui| {
                                    ui.set_width(card_inner_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&rec.prompt)
                                                .color(theme::text())
                                                .strong()
                                                .size(14.5),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(5.0);
                                    ui.horizontal_wrapped(|ui| {
                                        pill(
                                            ui,
                                            &format!("{}×{}", rec.width, rec.height),
                                            theme::quad_colors()[0],
                                        );
                                        pill(ui, &rec.backend, theme::quad_colors()[1]);
                                        if rec.duration_ms > 0 {
                                            pill(
                                                ui,
                                                &format!("{:.1}s", rec.duration_ms as f32 / 1000.0),
                                                theme::dim(),
                                            );
                                        }
                                        if rec.source_path.is_some() {
                                            pill(ui, "Edited", theme::quad_colors()[3]);
                                        }
                                    });

                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Attach to chat")
                                                        .color(theme::on_accent())
                                                        .strong()
                                                        .size(11.8),
                                                )
                                                .fill(theme::accent())
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::same(6.0))
                                                .min_size(Vec2::new(0.0, 26.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            action = Some(ImageStudioAction::AttachToChat(rec.path.clone()));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Edit this image")
                                                        .color(theme::text())
                                                        .size(11.8),
                                                )
                                                .fill(theme::card_elevated())
                                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                                .rounding(Rounding::same(6.0))
                                                .min_size(Vec2::new(0.0, 26.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            state.mode = ImageStudioMode::Edit;
                                            state.source_path = rec.path.display().to_string();
                                            state.notice = Some("Loaded into Edit (img2img) slot".into());
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Set as wallpaper")
                                                        .color(theme::text())
                                                        .size(11.8),
                                                )
                                                .fill(theme::card_elevated())
                                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                                .rounding(Rounding::same(6.0))
                                                .min_size(Vec2::new(0.0, 26.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            action = Some(ImageStudioAction::SetAsWallpaper(rec.path.clone()));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Copy path")
                                                        .color(theme::dim())
                                                        .size(11.5),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            ui.output_mut(|o| {
                                                o.copied_text = rec.path.display().to_string();
                                            });
                                            state.notice = Some("Copied image path to clipboard".into());
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Delete")
                                                        .color(theme::danger())
                                                        .size(11.5),
                                                )
                                                .fill(theme::badge_fill(theme::danger()))
                                                .stroke(Stroke::new(1.0_f32, theme::danger()))
                                                .rounding(Rounding::same(6.0))
                                                .min_size(Vec2::new(0.0, 26.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            action = Some(ImageStudioAction::Delete(rec.path.clone()));
                                        }
                                    });

                                    ui.add_space(10.0);
                                    if let Some(tex) = state.texture_for(&ctx, &rec.path) {
                                        let sz = tex.size_vec2();
                                        let max_w = card_inner_w.min(540.0);
                                        let max_h = 320.0_f32;
                                        let scale = (max_w / sz.x.max(1.0))
                                            .min(max_h / sz.y.max(1.0))
                                            .min(1.0);
                                        let draw_sz = sz * scale;
                                        Frame::none()
                                            .fill(theme::bg())
                                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                            .rounding(Rounding::same(8.0))
                                            .inner_margin(Margin::same(6.0))
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::Image::new((tex.id(), draw_sz))
                                                        .rounding(Rounding::same(6.0)),
                                                );
                                            });
                                    } else {
                                        ui.label(
                                            RichText::new(format!("Saved at {}", rec.path.display()))
                                                .color(theme::dim())
                                                .monospace()
                                                .size(11.5),
                                        );
                                    }
                                });
                        } else {
                            Frame::none()
                                .fill(theme::card())
                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::same(20.0))
                                .show(ui, |ui| {
                                    ui.set_width(card_inner_w);
                                    ui.label(
                                        RichText::new("Built-In Image Studio")
                                            .color(theme::text())
                                            .strong()
                                            .size(16.0),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                "Generate or edit images locally at zero cost with SDXS-512 (:8190), or switch to Gemini Image / OpenAI gpt-image-1. Agents in chat can also call `generate_image` and `edit_image` directly.",
                                            )
                                            .color(theme::dim())
                                            .size(12.2),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        if !state.records.is_empty() {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new("GENERATED GALLERY")
                                    .color(theme::faint())
                                    .strong()
                                    .size(10.5),
                            );
                            ui.add_space(6.0);
                            let recs = state.records.clone();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                for rec in &recs {
                                    let is_sel =
                                        state.selected_path.as_ref() == Some(&rec.path);
                                    let tex = state.texture_for(&ctx, &rec.path);
                                    let stroke_col = if is_sel {
                                        theme::accent()
                                    } else {
                                        theme::border_subtle()
                                    };
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(136.0, 152.0),
                                        Sense::click(),
                                    );
                                    let resp =
                                        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if ui.is_rect_visible(rect) {
                                        let p = ui.painter();
                                        p.rect(
                                            rect,
                                            Rounding::same(8.0),
                                            theme::card(),
                                            Stroke::new(if is_sel { 1.5_f32 } else { 1.0_f32 }, stroke_col),
                                        );
                                        let thumb = egui::Rect::from_min_size(
                                            rect.min + Vec2::new(6.0, 6.0),
                                            Vec2::new(124.0, 108.0),
                                        );
                                        p.rect_filled(thumb, Rounding::same(6.0), theme::bg());
                                        if let Some(t) = tex {
                                            p.image(
                                                t.id(),
                                                thumb,
                                                egui::Rect::from_min_max(
                                                    egui::pos2(0.0, 0.0),
                                                    egui::pos2(1.0, 1.0),
                                                ),
                                                Color32::WHITE,
                                            );
                                        }
                                        let cap_rect = egui::Rect::from_min_max(
                                            egui::pos2(rect.min.x + 7.0, thumb.max.y + 4.0),
                                            egui::pos2(rect.max.x - 7.0, rect.max.y - 4.0),
                                        );
                                        let cp = p.with_clip_rect(cap_rect);
                                        let g = cp.layout_no_wrap(
                                            rec.prompt.clone(),
                                            egui::FontId::proportional(10.8),
                                            theme::text_secondary(),
                                        );
                                        cp.galley(cap_rect.min, g, theme::text_secondary());
                                    }
                                    if resp.clicked() {
                                        state.selected_path = Some(rec.path.clone());
                                    }
                                }
                            });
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
