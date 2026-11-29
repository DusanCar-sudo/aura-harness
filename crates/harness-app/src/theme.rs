//! Themes: the palette, how it is applied to egui, and the Aura mark.
//!
//! Four themes ship: **Nature** (the current Aura identity — forest, cream,
//! gold), **Midnight** (cool counterpart), **Retro** (the ∞K edition, kept as
//! an opt-in), and **Paper** (light). Every panel reads its colours through
//! the accessors below, so switching a theme repaints the whole app.

use egui::{Color32, Context, Rounding, Stroke, Visuals};
use harness_core::config::ThemeChoice;
use std::sync::RwLock;

/// A complete colour set for one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub field: Color32,
    pub bubble: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// Accent: buttons, highlights, links, the brand mark.
    pub accent: Color32,
    /// Structure: borders and secondary fills.
    pub structure: Color32,
    /// Text drawn *on* the accent.
    pub on_accent: Color32,
    pub danger: Color32,
    pub warn: Color32,
    pub ok: Color32,
    pub info: Color32,
    /// The four stripes of the brand mark.
    pub stripes: [Color32; 4],
    pub dark: bool,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Nature is the default, so it must be constructible in a `static`.
const NATURE: Palette = Palette {
    bg: rgb(0x10, 0x13, 0x10),
    panel: rgb(0x15, 0x1a, 0x15),
    card: rgb(0x1c, 0x22, 0x1c),
    field: rgb(0x13, 0x17, 0x13),
    bubble: rgb(0x1c, 0x22, 0x1c),
    text: rgb(0xeb, 0xee, 0xe6),
    dim: rgb(0x88, 0x94, 0x86),
    accent: rgb(0xa8, 0xcc, 0x9b),
    structure: rgb(0x28, 0x32, 0x28),
    on_accent: rgb(0x10, 0x13, 0x10),
    danger: rgb(0xE4, 0x31, 0x2B),
    warn: rgb(0xF8, 0xB9, 0x1E),
    ok: rgb(0x2F, 0xAE, 0x4E),
    info: rgb(0x1A, 0xA6, 0xE0),
    stripes: [
        rgb(0x28, 0x32, 0x28),
        rgb(0x35, 0x42, 0x35),
        rgb(0x45, 0x54, 0x45),
        rgb(0xa8, 0xcc, 0x9b),
    ],
    dark: true,
};

const MIDNIGHT: Palette = Palette {
    bg: rgb(0x10, 0x12, 0x18),
    panel: rgb(0x16, 0x18, 0x22),
    card: rgb(0x1e, 0x21, 0x2d),
    field: rgb(0x14, 0x16, 0x20),
    bubble: rgb(0x1e, 0x21, 0x2d),
    text: rgb(0xee, 0xf0, 0xf4),
    dim: rgb(0x82, 0x8c, 0xa0),
    accent: rgb(0x7c, 0xa4, 0xe8),
    structure: rgb(0x28, 0x2d, 0x3d),
    on_accent: rgb(0x10, 0x12, 0x18),
    danger: rgb(0xf2, 0x5d, 0x5d),
    warn: rgb(0xf5, 0xc2, 0x4c),
    ok: rgb(0x4d, 0xcf, 0x8a),
    info: rgb(0x5c, 0xc8, 0xf0),
    stripes: [
        rgb(0x28, 0x2d, 0x3d),
        rgb(0x35, 0x3c, 0x50),
        rgb(0x42, 0x4b, 0x64),
        rgb(0x7c, 0xa4, 0xe8),
    ],
    dark: true,
};

/// ChatGPT modern dark theme: clean slate, neutral grays, subtle emerald.
const CHATGPT: Palette = Palette {
    bg: rgb(0x21, 0x21, 0x21),
    panel: rgb(0x17, 0x17, 0x17),
    card: rgb(0x2a, 0x2a, 0x2a),
    field: rgb(0x1b, 0x1b, 0x1b),
    bubble: rgb(0x2a, 0x2a, 0x2a),
    text: rgb(0xec, 0xec, 0xec),
    dim: rgb(0x8e, 0x8e, 0x8e),
    accent: rgb(0x10, 0xa3, 0x7f),
    structure: rgb(0x38, 0x38, 0x38),
    on_accent: rgb(0xff, 0xff, 0xff),
    danger: rgb(0xef, 0x44, 0x44),
    warn: rgb(0xf5, 0x9e, 0x0b),
    ok: rgb(0x10, 0xa3, 0x7f),
    info: rgb(0x3b, 0x82, 0xf6),
    stripes: [
        rgb(0x38, 0x38, 0x38),
        rgb(0x48, 0x48, 0x48),
        rgb(0x58, 0x58, 0x58),
        rgb(0x10, 0xa3, 0x7f),
    ],
    dark: true,
};

/// The retired ∞K identity, kept because it was asked for once.
const RETRO: Palette = Palette {
    bg: rgb(0x0b, 0x0b, 0x10),
    panel: rgb(0x14, 0x14, 0x1e),
    card: rgb(0x1c, 0x1c, 0x2a),
    field: rgb(0x10, 0x10, 0x18),
    bubble: rgb(0x24, 0x24, 0x36),
    text: rgb(0xf2, 0xf2, 0xf2),
    dim: rgb(0x8a, 0x8a, 0xa0),
    accent: rgb(0xff, 0x4f, 0xd8),
    structure: rgb(0x3a, 0x3a, 0x54),
    on_accent: rgb(0x0b, 0x0b, 0x10),
    danger: rgb(0xff, 0x4f, 0x6a),
    warn: rgb(0xff, 0xd3, 0x4f),
    ok: rgb(0x4f, 0xff, 0xa8),
    info: rgb(0x4f, 0xd8, 0xff),
    stripes: [
        rgb(0xff, 0x4f, 0xd8),
        rgb(0xff, 0xd3, 0x4f),
        rgb(0x4f, 0xff, 0xa8),
        rgb(0x4f, 0xd8, 0xff),
    ],
    dark: true,
};

const PAPER: Palette = Palette {
    bg: rgb(0xf4, 0xef, 0xdd),
    panel: rgb(0xec, 0xe6, 0xd0),
    card: rgb(0xe3, 0xdc, 0xc4),
    field: rgb(0xfa, 0xf7, 0xec),
    bubble: rgb(0xdd, 0xd5, 0xba),
    text: rgb(0x1d, 0x1c, 0x14),
    dim: rgb(0x6b, 0x67, 0x52),
    accent: rgb(0x8a, 0x67, 0x14),
    structure: rgb(0xb9, 0xb0, 0x93),
    on_accent: rgb(0xfa, 0xf7, 0xec),
    danger: rgb(0xa8, 0x1f, 0x1b),
    warn: rgb(0x9a, 0x6a, 0x06),
    ok: rgb(0x1f, 0x6b, 0x36),
    info: rgb(0x14, 0x5f, 0x86),
    stripes: [
        rgb(0xd0, 0x2b, 0x26),
        rgb(0xe0, 0xa1, 0x14),
        rgb(0x25, 0x95, 0x43),
        rgb(0x15, 0x8f, 0xc4),
    ],
    dark: false,
};

const EMBER: Palette = Palette {
    bg: rgb(0x0d, 0x0a, 0x09),
    panel: rgb(0x16, 0x11, 0x0f),
    card: rgb(0x1d, 0x17, 0x15),
    field: rgb(0x10, 0x0c, 0x0b),
    bubble: rgb(0x24, 0x1c, 0x19),
    text: rgb(0xf4, 0xe7, 0xdd),
    dim: rgb(0xa8, 0x91, 0x7f),
    accent: rgb(0xff, 0x8b, 0x3d),
    structure: rgb(0x4a, 0x36, 0x29),
    on_accent: rgb(0x14, 0x0d, 0x08),
    danger: rgb(0xff, 0x5f, 0x52),
    warn: rgb(0xff, 0xb0, 0x2e),
    ok: rgb(0x6c, 0xc0, 0x6a),
    info: rgb(0x5a, 0xa8, 0xff),
    stripes: [
        rgb(0xff, 0x5f, 0x52),
        rgb(0xff, 0xb0, 0x2e),
        rgb(0xff, 0x8b, 0x3d),
        rgb(0x5a, 0xa8, 0xff),
    ],
    dark: true,
};

const OCEAN: Palette = Palette {
    bg: rgb(0x04, 0x12, 0x1a),
    panel: rgb(0x0a, 0x1d, 0x27),
    card: rgb(0x0f, 0x27, 0x33),
    field: rgb(0x06, 0x16, 0x1e),
    bubble: rgb(0x12, 0x32, 0x41),
    text: rgb(0xdc, 0xf3, 0xf5),
    dim: rgb(0x7f, 0xa5, 0xad),
    accent: rgb(0x3f, 0xd6, 0xd0),
    structure: rgb(0x1d, 0x4d, 0x59),
    on_accent: rgb(0x04, 0x12, 0x1a),
    danger: rgb(0xff, 0x6b, 0x6b),
    warn: rgb(0xff, 0xcc, 0x66),
    ok: rgb(0x4f, 0xe0, 0xa0),
    info: rgb(0x57, 0xc7, 0xff),
    stripes: [
        rgb(0xff, 0x6b, 0x6b),
        rgb(0xff, 0xcc, 0x66),
        rgb(0x4f, 0xe0, 0xa0),
        rgb(0x57, 0xc7, 0xff),
    ],
    dark: true,
};

const DRACULA: Palette = Palette {
    bg: rgb(0x17, 0x14, 0x21),
    panel: rgb(0x1e, 0x1a, 0x2b),
    card: rgb(0x26, 0x21, 0x36),
    field: rgb(0x14, 0x11, 0x19),
    bubble: rgb(0x2e, 0x28, 0x42),
    text: rgb(0xf2, 0xec, 0xff),
    dim: rgb(0x9d, 0x93, 0xb8),
    accent: rgb(0xff, 0x79, 0xc6),
    structure: rgb(0x45, 0x3d, 0x61),
    on_accent: rgb(0x17, 0x0f, 0x1a),
    danger: rgb(0xff, 0x55, 0x55),
    warn: rgb(0xf1, 0xfa, 0x8c),
    ok: rgb(0x50, 0xfa, 0x7b),
    info: rgb(0x8b, 0xe9, 0xfd),
    stripes: [
        rgb(0xff, 0x55, 0x55),
        rgb(0xf1, 0xfa, 0x8c),
        rgb(0x50, 0xfa, 0x7b),
        rgb(0x8b, 0xe9, 0xfd),
    ],
    dark: true,
};

const SOLARIZED: Palette = Palette {
    bg: rgb(0xfd, 0xf6, 0xe3),
    panel: rgb(0xee, 0xe8, 0xd5),
    card: rgb(0xe4, 0xdd, 0xc8),
    field: rgb(0xff, 0xfd, 0xf5),
    bubble: rgb(0xdc, 0xd4, 0xbc),
    text: rgb(0x36, 0x40, 0x4a),
    dim: rgb(0x6c, 0x7a, 0x80),
    accent: rgb(0x26, 0x8b, 0xd2),
    structure: rgb(0xc9, 0xc0, 0xa6),
    on_accent: rgb(0xfd, 0xf6, 0xe3),
    danger: rgb(0xdc, 0x32, 0x2f),
    warn: rgb(0xb5, 0x89, 0x00),
    ok: rgb(0x85, 0x99, 0x00),
    info: rgb(0x2a, 0xa1, 0x98),
    stripes: [
        rgb(0xdc, 0x32, 0x2f),
        rgb(0xb5, 0x89, 0x00),
        rgb(0x85, 0x99, 0x00),
        rgb(0x26, 0x8b, 0xd2),
    ],
    dark: false,
};

const GRAPHITE: Palette = Palette {
    bg: rgb(0xf2, 0xf3, 0xf5),
    panel: rgb(0xe7, 0xe9, 0xec),
    card: rgb(0xdf, 0xe1, 0xe5),
    field: rgb(0xff, 0xff, 0xff),
    bubble: rgb(0xd4, 0xd7, 0xdc),
    text: rgb(0x1c, 0x1f, 0x23),
    dim: rgb(0x5f, 0x66, 0x6e),
    accent: rgb(0x2f, 0x6f, 0xeb),
    structure: rgb(0xc2, 0xc6, 0xcc),
    on_accent: rgb(0xff, 0xff, 0xff),
    danger: rgb(0xd1, 0x24, 0x2f),
    warn: rgb(0x9a, 0x67, 0x00),
    ok: rgb(0x1a, 0x7f, 0x37),
    info: rgb(0x09, 0x69, 0xda),
    stripes: [
        rgb(0xd1, 0x24, 0x2f),
        rgb(0xbf, 0x87, 0x00),
        rgb(0x1a, 0x7f, 0x37),
        rgb(0x09, 0x69, 0xda),
    ],
    dark: false,
};

pub fn palette_for(choice: ThemeChoice) -> Palette {
    match choice {
        ThemeChoice::Nature => NATURE,
        ThemeChoice::Midnight => MIDNIGHT,
        ThemeChoice::ChatGpt => CHATGPT,
        ThemeChoice::Retro => RETRO,
        ThemeChoice::Paper => PAPER,
        ThemeChoice::Ember => EMBER,
        ThemeChoice::Ocean => OCEAN,
        ThemeChoice::Dracula => DRACULA,
        ThemeChoice::Solarized => SOLARIZED,
        ThemeChoice::Graphite => GRAPHITE,
    }
}

/// The palette in force. Panels read it through the accessors below rather
/// than holding colours of their own, so a theme switch is a single write.
static CURRENT: RwLock<Palette> = RwLock::new(NATURE);

fn current() -> Palette {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

// ---- accessors used by every panel ---------------------------------------

pub fn bg() -> Color32 {
    current().bg
}
pub fn panel() -> Color32 {
    current().panel
}
pub fn card() -> Color32 {
    current().card
}
pub fn field() -> Color32 {
    current().field
}
pub fn bubble() -> Color32 {
    current().bubble
}
pub fn text() -> Color32 {
    current().text
}
pub fn text_secondary() -> Color32 {
    text_secondary_for(current())
}
pub fn dim() -> Color32 {
    current().dim
}
pub fn faint() -> Color32 {
    let d = current().dim;
    Color32::from_rgba_unmultiplied(d.r(), d.g(), d.b(), 145)
}
pub fn accent() -> Color32 {
    current().accent
}
pub fn accent_soft() -> Color32 {
    let a = current().accent;
    let alpha = if current().dark { 36 } else { 28 };
    Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), alpha)
}
pub fn structure() -> Color32 {
    current().structure
}
pub fn border_subtle() -> Color32 {
    border_subtle_for(current())
}
pub fn border_strong() -> Color32 {
    border_strong_for(current())
}
pub fn on_accent() -> Color32 {
    current().on_accent
}
pub fn danger() -> Color32 {
    current().danger
}
pub fn warn() -> Color32 {
    current().warn
}
pub fn ok() -> Color32 {
    current().ok
}
#[allow(dead_code)]
pub fn info() -> Color32 {
    current().info
}
#[allow(dead_code)]
pub fn is_dark() -> bool {
    current().dark
}

pub fn badge_fill(color: Color32) -> Color32 {
    let alpha = if current().dark { 34 } else { 26 };
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn badge_stroke(color: Color32) -> Color32 {
    let alpha = if current().dark { 96 } else { 84 };
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn text_secondary_for(p: Palette) -> Color32 {
    let mix = |a: u8, b: u8| ((a as u16 * 72 + b as u16 * 28) / 100) as u8;
    Color32::from_rgb(
        mix(p.text.r(), p.dim.r()),
        mix(p.text.g(), p.dim.g()),
        mix(p.text.b(), p.dim.b()),
    )
}

fn border_subtle_for(p: Palette) -> Color32 {
    if p.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 20)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 24)
    }
}

fn border_strong_for(p: Palette) -> Color32 {
    if p.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 38)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 44)
    }
}

/// Load crisp system proportional and monospace fonts ahead of egui's bundled
/// fallbacks (keeping egui's symbol/emoji fonts underneath so glyphs never
/// render as missing boxes). Safe on machines without these paths.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut changed = false;

    let sans_candidates = [
        "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
        "/usr/share/fonts/inter/Inter-Regular.ttf",
        "/usr/share/fonts/TTF/Inter-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in sans_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "aura-sans".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.insert(0, "aura-sans".to_owned());
            }
            changed = true;
            break;
        }
    }

    let mono_candidates = [
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "aura-mono".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.insert(0, "aura-mono".to_owned());
            }
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.push("aura-mono".to_owned());
            }
            changed = true;
            break;
        }
    }

    if changed {
        ctx.set_fonts(fonts);
    }
}

/// Apply a theme to egui and make it the palette the panels read.
pub fn apply(ctx: &Context, choice: ThemeChoice) {
    let p = palette_for(choice);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = p;

    let mut style = (*ctx.style()).clone();
    style.animation_time = 0.14;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(14.0);
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.scroll.handle_min_length = 28.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(11.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(13.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(12.5, egui::FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(18.0, egui::FontFamily::Proportional),
    );
    ctx.set_style(style);

    let subtle = border_subtle_for(p);
    let strong = border_strong_for(p);
    let secondary = text_secondary_for(p);

    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.panel;
    v.window_fill = p.card;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.card;
    v.code_bg_color = p.field;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0_f32, strong);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(8.0);
    let shadow_alpha = if p.dark { 96 } else { 28 };
    let shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 22.0,
        spread: 0.0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, shadow_alpha),
    };
    v.window_shadow = shadow;
    v.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 4.0),
        blur: 14.0,
        spread: 0.0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, shadow_alpha),
    };
    v.selection.bg_fill = p.accent.gamma_multiply(0.24);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);

    let rounding = Rounding::same(7.0);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, subtle);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, secondary);
    v.widgets.noninteractive.rounding = rounding;

    v.widgets.inactive.bg_fill = p.card;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, subtle);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.rounding = rounding;
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = p.bubble;
    v.widgets.hovered.weak_bg_fill = p.bubble;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent.gamma_multiply(0.7));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.rounding = rounding;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = p.structure;
    v.widgets.active.weak_bg_fill = p.structure;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.active.rounding = rounding;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = p.bubble;
    v.widgets.open.weak_bg_fill = p.bubble;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.open.rounding = rounding;
    v.widgets.open.expansion = 0.0;

    ctx.set_visuals(v);
}

/// A four-stripe accent bar, drawn to the given width.
pub fn stripes(ui: &mut egui::Ui, width: f32) {
    stripes_height(ui, width, 2.5);
}

/// A four-stripe accent bar with explicit height.
pub fn stripes_height(ui: &mut egui::Ui, width: f32, height: f32) {
    let p = current();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let step = rect.width() / p.stripes.len() as f32;
    let painter = ui.painter();
    for (i, color) in p.stripes.iter().enumerate() {
        let min = egui::pos2(rect.min.x + step * i as f32, rect.min.y);
        let rounding = if i == 0 {
            Rounding {
                nw: 1.5,
                sw: 1.5,
                ne: 0.0,
                se: 0.0,
            }
        } else if i + 1 == p.stripes.len() {
            Rounding {
                nw: 0.0,
                sw: 0.0,
                ne: 1.5,
                se: 1.5,
            }
        } else {
            Rounding::ZERO
        };
        painter.rect_filled(
            egui::Rect::from_min_size(min, egui::vec2(step, rect.height())),
            rounding,
            *color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_distinct_and_legible() {
        let all = [
            (ThemeChoice::Nature, NATURE),
            (ThemeChoice::Midnight, MIDNIGHT),
            (ThemeChoice::ChatGpt, CHATGPT),
            (ThemeChoice::Retro, RETRO),
            (ThemeChoice::Paper, PAPER),
            (ThemeChoice::Ember, EMBER),
            (ThemeChoice::Ocean, OCEAN),
            (ThemeChoice::Dracula, DRACULA),
            (ThemeChoice::Solarized, SOLARIZED),
            (ThemeChoice::Graphite, GRAPHITE),
        ];
        for (i, (choice, p)) in all.iter().enumerate() {
            assert_eq!(palette_for(*choice), *p);
            // Text must differ from its background, or nothing is readable.
            assert_ne!(p.text, p.bg, "{choice:?} text matches its background");
            assert_ne!(p.accent, p.bg, "{choice:?} accent vanishes");
            // No two themes may be identical.
            for (j, (other, q)) in all.iter().enumerate() {
                if i != j {
                    assert_ne!(p, q, "{choice:?} duplicates {other:?}");
                }
            }
        }
        assert!(!PAPER.dark, "paper is the light theme");
        assert!(NATURE.dark);
        assert!(
            !SOLARIZED.dark && !GRAPHITE.dark,
            "solarized/graphite are light"
        );
        // Every theme must carry all four brand stripes without repeats.
        for (choice, p) in all {
            for (i, a) in p.stripes.iter().enumerate() {
                for (j, b) in p.stripes.iter().enumerate() {
                    if i != j {
                        assert_ne!(a, b, "{choice:?} stripe {i} equals {j}");
                    }
                }
            }
        }
        // The light themes must stay readable: dark text, light background.
        for (choice, p) in [
            (ThemeChoice::Solarized, SOLARIZED),
            (ThemeChoice::Graphite, GRAPHITE),
        ] {
            let sum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
            assert!(sum(p.text) < 400, "{choice:?} text too light");
            assert!(sum(p.bg) > 600, "{choice:?} bg too dark");
        }
    }

    #[test]
    fn accessors_track_the_applied_theme() {
        // Defaults to Nature before anything is applied.
        assert_eq!(text(), NATURE.text);

        let ctx = egui::Context::default();
        apply(&ctx, ThemeChoice::Dracula);
        assert_eq!(text(), DRACULA.text);
        apply(&ctx, ThemeChoice::Paper);
        assert_eq!(text(), PAPER.text);
        assert_eq!(accent(), PAPER.accent);
        assert_eq!(field(), PAPER.field);
        assert_eq!(structure(), PAPER.structure);

        apply(&ctx, ThemeChoice::Nature);
        assert_eq!(text(), NATURE.text);
    }
}
