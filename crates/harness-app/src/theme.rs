//! Themes: canonical Aura Circle 10-World Studio palettes + preserved legacy palettes,
//! egui visuals, fixed 4-stripe Aura spectrum bar, and animated orbital medallion.

use egui::{Color32, Context, Pos2, Rect, Rounding, Stroke, Vec2, Visuals};
use harness_core::config::ThemeChoice;
use std::f32::consts::TAU;
use std::sync::RwLock;

/// Canonical fixed 4-stripe Aura spectrum (never themed or desaturated).
pub const FIXED_STRIPES: [Color32; 4] = [
    rgb(0xE4, 0x31, 0x2B), // Red
    rgb(0xF8, 0xB9, 0x1E), // Amber
    rgb(0x2F, 0xAE, 0x4E), // Green
    rgb(0x1A, 0xA6, 0xE0), // Cyan
];

/// A complete colour set for one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_elevated: Color32,
    pub field: Color32,
    pub bubble: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// Accent: buttons, highlights, links, active borders.
    pub accent: Color32,
    /// Structure: borders and secondary fills.
    pub structure: Color32,
    /// Text drawn *on* the accent.
    pub on_accent: Color32,
    pub danger: Color32,
    pub warn: Color32,
    pub ok: Color32,
    pub info: Color32,
    /// 4-quadrant Studio orbital accents (Apis Teal, Code Gold, Harness Coral, Observer Violet).
    pub quad_teal: Color32,
    pub quad_gold: Color32,
    pub quad_coral: Color32,
    pub quad_violet: Color32,
    /// The four fixed spectrum stripes of the Aura brand mark.
    pub stripes: [Color32; 4],
    pub dark: bool,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// ─────────────────────────────────────────────────────────────────────────────
// Aura Circle Studio — 10 Canonical Worlds (from /mnt/agentmem/brand/aura-circle/tokens.json)
// ─────────────────────────────────────────────────────────────────────────────

/// Default Studio dark theme: Obsidian & Warm Ivory.
const AURA_CIRCLE: Palette = Palette {
    bg: rgb(0x0B, 0x0B, 0x0E),
    panel: rgb(0x10, 0x10, 0x15),
    card: rgb(0x15, 0x15, 0x1C),
    card_elevated: rgb(0x1D, 0x1D, 0x26),
    field: rgb(0x0D, 0x0D, 0x12),
    bubble: rgb(0x1D, 0x1D, 0x26),
    text: rgb(0xF7, 0xF5, 0xF0),
    dim: rgb(0x6E, 0x6D, 0x78),
    accent: rgb(0xF5, 0xEF, 0xE1),
    structure: rgb(0x25, 0x25, 0x31),
    on_accent: rgb(0x0E, 0x0E, 0x11),
    danger: rgb(0xF2, 0x4E, 0x3E),
    warn: rgb(0xF6, 0xC8, 0x6E),
    ok: rgb(0x2D, 0xD4, 0xA8),
    info: rgb(0x58, 0xB8, 0xF6),
    quad_teal: rgb(0x2D, 0xD4, 0xA8),
    quad_gold: rgb(0xF6, 0xC8, 0x6E),
    quad_coral: rgb(0xF2, 0x4E, 0x3E),
    quad_violet: rgb(0x9B, 0x5C, 0xF6),
    stripes: FIXED_STRIPES,
    dark: true,
};

/// Classic Studio dark: Botanical Forest & Sage.
const NATURE: Palette = Palette {
    bg: rgb(0x0F, 0x13, 0x0F),
    panel: rgb(0x14, 0x1A, 0x14),
    card: rgb(0x1B, 0x22, 0x1B),
    card_elevated: rgb(0x23, 0x2C, 0x23),
    field: rgb(0x12, 0x16, 0x12),
    bubble: rgb(0x23, 0x2C, 0x23),
    text: rgb(0xEB, 0xEE, 0xE6),
    dim: rgb(0x74, 0x80, 0x72),
    accent: rgb(0xA8, 0xCC, 0x9B),
    structure: rgb(0x28, 0x32, 0x28),
    on_accent: rgb(0x0F, 0x13, 0x0F),
    danger: rgb(0xE8, 0x52, 0x4A),
    warn: rgb(0xF2, 0xBF, 0x4F),
    ok: rgb(0x4D, 0xCE, 0xA6),
    info: rgb(0x5C, 0xC8, 0xF0),
    quad_teal: rgb(0x4D, 0xCE, 0xA6),
    quad_gold: rgb(0xF2, 0xBF, 0x4F),
    quad_coral: rgb(0xE8, 0x52, 0x4A),
    quad_violet: rgb(0x9A, 0x7A, 0xEC),
    stripes: FIXED_STRIPES,
    dark: true,
};

/// Classic Studio light: Cotton Vellum & Ink.
const ATELIER_PAPER: Palette = Palette {
    bg: rgb(0xF4, 0xEF, 0xDD),
    panel: rgb(0xEB, 0xE4, 0xCE),
    card: rgb(0xFA, 0xF7, 0xEC),
    card_elevated: rgb(0xE5, 0xDE, 0xC4),
    field: rgb(0xF0, 0xEA, 0xD6),
    bubble: rgb(0xE5, 0xDE, 0xC4),
    text: rgb(0x1D, 0x1C, 0x14),
    dim: rgb(0x7D, 0x78, 0x64),
    accent: rgb(0x1D, 0x1C, 0x14),
    structure: rgb(0xCF, 0xC6, 0xAA),
    on_accent: rgb(0xFA, 0xF7, 0xEC),
    danger: rgb(0xB8, 0x28, 0x22),
    warn: rgb(0x9C, 0x6B, 0x08),
    ok: rgb(0x14, 0x7A, 0x6E),
    info: rgb(0x15, 0x77, 0xA8),
    quad_teal: rgb(0x14, 0x7A, 0x6E),
    quad_gold: rgb(0x9C, 0x6B, 0x08),
    quad_coral: rgb(0xB8, 0x28, 0x22),
    quad_violet: rgb(0x6D, 0x3D, 0xB8),
    stripes: FIXED_STRIPES,
    dark: false,
};

const COPPER_BASALT: Palette = Palette {
    bg: rgb(0x10, 0x11, 0x13),
    panel: rgb(0x15, 0x16, 0x19),
    card: rgb(0x1B, 0x1D, 0x21),
    card_elevated: rgb(0x24, 0x26, 0x2C),
    field: rgb(0x12, 0x13, 0x16),
    bubble: rgb(0x24, 0x26, 0x2C),
    text: rgb(0xF4, 0xEE, 0xE6),
    dim: rgb(0x74, 0x72, 0x70),
    accent: rgb(0xE8, 0x8D, 0x56),
    structure: rgb(0x2D, 0x30, 0x37),
    on_accent: rgb(0x14, 0x0E, 0x0A),
    danger: rgb(0xEB, 0x5E, 0x55),
    warn: rgb(0xF2, 0xC9, 0x7D),
    ok: rgb(0x3E, 0xD6, 0xB5),
    info: rgb(0x6C, 0xB8, 0xF5),
    quad_teal: rgb(0x3E, 0xD6, 0xB5),
    quad_gold: rgb(0xF2, 0xC9, 0x7D),
    quad_coral: rgb(0xEB, 0x5E, 0x55),
    quad_violet: rgb(0x9E, 0x8C, 0xF2),
    stripes: FIXED_STRIPES,
    dark: true,
};

const KYOTO_VERMILION: Palette = Palette {
    bg: rgb(0x0E, 0x10, 0x0F),
    panel: rgb(0x14, 0x16, 0x15),
    card: rgb(0x1A, 0x1D, 0x1B),
    card_elevated: rgb(0x23, 0x27, 0x24),
    field: rgb(0x11, 0x13, 0x12),
    bubble: rgb(0x23, 0x27, 0x24),
    text: rgb(0xF5, 0xEA, 0xD6),
    dim: rgb(0x73, 0x73, 0x6A),
    accent: rgb(0xF0, 0x5A, 0x47),
    structure: rgb(0x2C, 0x31, 0x2D),
    on_accent: rgb(0xFF, 0xF8, 0xF4),
    danger: rgb(0xF0, 0x5A, 0x47),
    warn: rgb(0xE8, 0xB9, 0x62),
    ok: rgb(0xB9, 0xD4, 0x8B),
    info: rgb(0x78, 0xC4, 0xD4),
    quad_teal: rgb(0xB9, 0xD4, 0x8B),
    quad_gold: rgb(0xE8, 0xB9, 0x62),
    quad_coral: rgb(0xF0, 0x5A, 0x47),
    quad_violet: rgb(0xC0, 0x8A, 0xD8),
    stripes: FIXED_STRIPES,
    dark: true,
};

const SAFFRON_INDIGO: Palette = Palette {
    bg: rgb(0x09, 0x0D, 0x1C),
    panel: rgb(0x0E, 0x14, 0x29),
    card: rgb(0x14, 0x1C, 0x36),
    card_elevated: rgb(0x1C, 0x26, 0x47),
    field: rgb(0x0B, 0x10, 0x22),
    bubble: rgb(0x1C, 0x26, 0x47),
    text: rgb(0xF3, 0xF5, 0xFA),
    dim: rgb(0x66, 0x73, 0x96),
    accent: rgb(0xF7, 0xB5, 0x38),
    structure: rgb(0x24, 0x31, 0x59),
    on_accent: rgb(0x11, 0x13, 0x1E),
    danger: rgb(0xE8, 0x5D, 0x75),
    warn: rgb(0xF7, 0xB5, 0x38),
    ok: rgb(0x48, 0xD6, 0xE8),
    info: rgb(0x48, 0xD6, 0xE8),
    quad_teal: rgb(0x48, 0xD6, 0xE8),
    quad_gold: rgb(0xF7, 0xB5, 0x38),
    quad_coral: rgb(0xE8, 0x5D, 0x75),
    quad_violet: rgb(0xA4, 0x84, 0xFF),
    stripes: FIXED_STRIPES,
    dark: true,
};

const PORCELAIN_COBALT: Palette = Palette {
    bg: rgb(0xF2, 0xF4, 0xF9),
    panel: rgb(0xE8, 0xEC, 0xF5),
    card: rgb(0xFF, 0xFF, 0xFF),
    card_elevated: rgb(0xDF, 0xE6, 0xF4),
    field: rgb(0xEE, 0xF1, 0xF8),
    bubble: rgb(0xDF, 0xE6, 0xF4),
    text: rgb(0x12, 0x18, 0x2B),
    dim: rgb(0x76, 0x82, 0x9C),
    accent: rgb(0x1D, 0x4E, 0xD8),
    structure: rgb(0xC8, 0xD2, 0xE8),
    on_accent: rgb(0xFF, 0xFF, 0xFF),
    danger: rgb(0xD9, 0x4B, 0x34),
    warn: rgb(0xB8, 0x6B, 0x10),
    ok: rgb(0x0E, 0x87, 0x74),
    info: rgb(0x1D, 0x4E, 0xD8),
    quad_teal: rgb(0x0E, 0x87, 0x74),
    quad_gold: rgb(0xB8, 0x6B, 0x10),
    quad_coral: rgb(0xD9, 0x4B, 0x34),
    quad_violet: rgb(0x6D, 0x3B, 0xD6),
    stripes: FIXED_STRIPES,
    dark: false,
};

const ESPRESSO_ROSE: Palette = Palette {
    bg: rgb(0x14, 0x10, 0x0E),
    panel: rgb(0x1B, 0x15, 0x13),
    card: rgb(0x23, 0x1C, 0x19),
    card_elevated: rgb(0x2D, 0x24, 0x20),
    field: rgb(0x17, 0x12, 0x10),
    bubble: rgb(0x2D, 0x24, 0x20),
    text: rgb(0xFA, 0xF1, 0xEC),
    dim: rgb(0x82, 0x72, 0x6B),
    accent: rgb(0xE8, 0xA6, 0x98),
    structure: rgb(0x3A, 0x2E, 0x29),
    on_accent: rgb(0x1A, 0x11, 0x0E),
    danger: rgb(0xE8, 0x62, 0x5E),
    warn: rgb(0xF3, 0xCF, 0x7A),
    ok: rgb(0x7F, 0xD6, 0xB2),
    info: rgb(0x7A, 0xC2, 0xE8),
    quad_teal: rgb(0x7F, 0xD6, 0xB2),
    quad_gold: rgb(0xF3, 0xCF, 0x7A),
    quad_coral: rgb(0xE8, 0x62, 0x5E),
    quad_violet: rgb(0xC5, 0x92, 0xE8),
    stripes: FIXED_STRIPES,
    dark: true,
};

const ARCTIC_LIME: Palette = Palette {
    bg: rgb(0x0D, 0x11, 0x16),
    panel: rgb(0x12, 0x17, 0x1E),
    card: rgb(0x18, 0x1F, 0x28),
    card_elevated: rgb(0x21, 0x2A, 0x36),
    field: rgb(0x0F, 0x14, 0x1B),
    bubble: rgb(0x21, 0x2A, 0x36),
    text: rgb(0xF0, 0xF6, 0xFC),
    dim: rgb(0x64, 0x74, 0x86),
    accent: rgb(0xC6, 0xF2, 0x4B),
    structure: rgb(0x2A, 0x35, 0x44),
    on_accent: rgb(0x0E, 0x14, 0x0B),
    danger: rgb(0xF7, 0x5B, 0x65),
    warn: rgb(0xF7, 0xC9, 0x48),
    ok: rgb(0x5E, 0xD2, 0xF7),
    info: rgb(0x5E, 0xD2, 0xF7),
    quad_teal: rgb(0x5E, 0xD2, 0xF7),
    quad_gold: rgb(0xF7, 0xC9, 0x48),
    quad_coral: rgb(0xF7, 0x5B, 0x65),
    quad_violet: rgb(0xAE, 0x84, 0xFF),
    stripes: FIXED_STRIPES,
    dark: true,
};

const PLUM_AMBER: Palette = Palette {
    bg: rgb(0x12, 0x0C, 0x17),
    panel: rgb(0x18, 0x11, 0x1F),
    card: rgb(0x20, 0x17, 0x29),
    card_elevated: rgb(0x2B, 0x1F, 0x37),
    field: rgb(0x15, 0x0E, 0x1B),
    bubble: rgb(0x2B, 0x1F, 0x37),
    text: rgb(0xF8, 0xF2, 0xFC),
    dim: rgb(0x7A, 0x69, 0x8A),
    accent: rgb(0xF6, 0xB7, 0x3C),
    structure: rgb(0x38, 0x28, 0x48),
    on_accent: rgb(0x18, 0x10, 0x1C),
    danger: rgb(0xF2, 0x68, 0x88),
    warn: rgb(0xF6, 0xB7, 0x3C),
    ok: rgb(0x38, 0xDF, 0xC4),
    info: rgb(0x78, 0xC4, 0xF5),
    quad_teal: rgb(0x38, 0xDF, 0xC4),
    quad_gold: rgb(0xF6, 0xB7, 0x3C),
    quad_coral: rgb(0xF2, 0x68, 0x88),
    quad_violet: rgb(0xC2, 0x88, 0xFF),
    stripes: FIXED_STRIPES,
    dark: true,
};

// ─────────────────────────────────────────────────────────────────────────────
// Preserved Classic / Legacy Palettes
// ─────────────────────────────────────────────────────────────────────────────

const MIDNIGHT: Palette = Palette {
    bg: rgb(0x10, 0x12, 0x18),
    panel: rgb(0x16, 0x18, 0x22),
    card: rgb(0x1E, 0x21, 0x2D),
    card_elevated: rgb(0x26, 0x2A, 0x3A),
    field: rgb(0x14, 0x16, 0x20),
    bubble: rgb(0x1E, 0x21, 0x2D),
    text: rgb(0xEE, 0xF0, 0xF4),
    dim: rgb(0x82, 0x8C, 0xA0),
    accent: rgb(0x7C, 0xA4, 0xE8),
    structure: rgb(0x28, 0x2D, 0x3D),
    on_accent: rgb(0x10, 0x12, 0x18),
    danger: rgb(0xF2, 0x5D, 0x5D),
    warn: rgb(0xF5, 0xC2, 0x4C),
    ok: rgb(0x4D, 0xCF, 0x8A),
    info: rgb(0x5C, 0xC8, 0xF0),
    quad_teal: rgb(0x4D, 0xCF, 0x8A),
    quad_gold: rgb(0xF5, 0xC2, 0x4C),
    quad_coral: rgb(0xF2, 0x5D, 0x5D),
    quad_violet: rgb(0x9A, 0x84, 0xF4),
    stripes: FIXED_STRIPES,
    dark: true,
};

const CHATGPT: Palette = Palette {
    bg: rgb(0x21, 0x21, 0x21),
    panel: rgb(0x17, 0x17, 0x17),
    card: rgb(0x2A, 0x2A, 0x2A),
    card_elevated: rgb(0x34, 0x34, 0x34),
    field: rgb(0x1B, 0x1B, 0x1B),
    bubble: rgb(0x2A, 0x2A, 0x2A),
    text: rgb(0xEC, 0xEC, 0xEC),
    dim: rgb(0x8E, 0x8E, 0x8E),
    accent: rgb(0x10, 0xA3, 0x7F),
    structure: rgb(0x38, 0x38, 0x38),
    on_accent: rgb(0xFF, 0xFF, 0xFF),
    danger: rgb(0xEF, 0x44, 0x44),
    warn: rgb(0xF5, 0x9E, 0x0B),
    ok: rgb(0x10, 0xA3, 0x7F),
    info: rgb(0x3B, 0x82, 0xF6),
    quad_teal: rgb(0x10, 0xA3, 0x7F),
    quad_gold: rgb(0xF5, 0x9E, 0x0B),
    quad_coral: rgb(0xEF, 0x44, 0x44),
    quad_violet: rgb(0x8B, 0x5C, 0xF6),
    stripes: FIXED_STRIPES,
    dark: true,
};

const RETRO: Palette = Palette {
    bg: rgb(0x0B, 0x0B, 0x10),
    panel: rgb(0x14, 0x14, 0x1E),
    card: rgb(0x1C, 0x1C, 0x2A),
    card_elevated: rgb(0x24, 0x24, 0x36),
    field: rgb(0x10, 0x10, 0x18),
    bubble: rgb(0x24, 0x24, 0x36),
    text: rgb(0xF2, 0xF2, 0xF2),
    dim: rgb(0x8A, 0x8A, 0xA0),
    accent: rgb(0xFF, 0x4F, 0xD8),
    structure: rgb(0x3A, 0x3A, 0x54),
    on_accent: rgb(0x0B, 0x0B, 0x10),
    danger: rgb(0xFF, 0x4F, 0x6A),
    warn: rgb(0xFF, 0xD3, 0x4F),
    ok: rgb(0x4F, 0xFF, 0xA8),
    info: rgb(0x4F, 0xD8, 0xFF),
    quad_teal: rgb(0x4F, 0xFF, 0xA8),
    quad_gold: rgb(0xFF, 0xD3, 0x4F),
    quad_coral: rgb(0xFF, 0x4F, 0x6A),
    quad_violet: rgb(0xFF, 0x4F, 0xD8),
    stripes: FIXED_STRIPES,
    dark: true,
};

const PAPER: Palette = Palette {
    bg: rgb(0xF4, 0xEF, 0xDD),
    panel: rgb(0xEC, 0xE6, 0xD0),
    card: rgb(0xE3, 0xDC, 0xC4),
    card_elevated: rgb(0xDD, 0xD5, 0xBA),
    field: rgb(0xFA, 0xF7, 0xEC),
    bubble: rgb(0xDD, 0xD5, 0xBA),
    text: rgb(0x1D, 0x1C, 0x14),
    dim: rgb(0x6B, 0x67, 0x52),
    accent: rgb(0x8A, 0x67, 0x14),
    structure: rgb(0xB9, 0xB0, 0x93),
    on_accent: rgb(0xFA, 0xF7, 0xEC),
    danger: rgb(0xA8, 0x1F, 0x1B),
    warn: rgb(0x9A, 0x6A, 0x06),
    ok: rgb(0x1F, 0x6B, 0x36),
    info: rgb(0x14, 0x5F, 0x86),
    quad_teal: rgb(0x1F, 0x6B, 0x36),
    quad_gold: rgb(0x8A, 0x67, 0x14),
    quad_coral: rgb(0xA8, 0x1F, 0x1B),
    quad_violet: rgb(0x6D, 0x3D, 0xB8),
    stripes: FIXED_STRIPES,
    dark: false,
};

const EMBER: Palette = Palette {
    bg: rgb(0x0D, 0x0A, 0x09),
    panel: rgb(0x16, 0x11, 0x0F),
    card: rgb(0x1D, 0x17, 0x15),
    card_elevated: rgb(0x24, 0x1C, 0x19),
    field: rgb(0x10, 0x0C, 0x0B),
    bubble: rgb(0x24, 0x1C, 0x19),
    text: rgb(0xF4, 0xE7, 0xDD),
    dim: rgb(0xA8, 0x91, 0x7F),
    accent: rgb(0xFF, 0x8B, 0x3D),
    structure: rgb(0x4A, 0x36, 0x29),
    on_accent: rgb(0x14, 0x0D, 0x08),
    danger: rgb(0xFF, 0x5F, 0x52),
    warn: rgb(0xFF, 0xB0, 0x2E),
    ok: rgb(0x6C, 0xC0, 0x6A),
    info: rgb(0x5A, 0xA8, 0xFF),
    quad_teal: rgb(0x6C, 0xC0, 0x6A),
    quad_gold: rgb(0xFF, 0xB0, 0x2E),
    quad_coral: rgb(0xFF, 0x5F, 0x52),
    quad_violet: rgb(0xB3, 0x88, 0xFF),
    stripes: FIXED_STRIPES,
    dark: true,
};

const OCEAN: Palette = Palette {
    bg: rgb(0x04, 0x12, 0x1A),
    panel: rgb(0x0A, 0x1D, 0x27),
    card: rgb(0x0F, 0x27, 0x33),
    card_elevated: rgb(0x12, 0x32, 0x41),
    field: rgb(0x06, 0x16, 0x1E),
    bubble: rgb(0x12, 0x32, 0x41),
    text: rgb(0xDC, 0xF3, 0xF5),
    dim: rgb(0x7F, 0xA5, 0xAD),
    accent: rgb(0x3F, 0xD6, 0xD0),
    structure: rgb(0x1D, 0x4D, 0x59),
    on_accent: rgb(0x04, 0x12, 0x1A),
    danger: rgb(0xFF, 0x6B, 0x6B),
    warn: rgb(0xFF, 0xCC, 0x66),
    ok: rgb(0x4F, 0xE0, 0xA0),
    info: rgb(0x57, 0xC7, 0xFF),
    quad_teal: rgb(0x3F, 0xD6, 0xD0),
    quad_gold: rgb(0xFF, 0xCC, 0x66),
    quad_coral: rgb(0xFF, 0x6B, 0x6B),
    quad_violet: rgb(0x9E, 0x86, 0xFF),
    stripes: FIXED_STRIPES,
    dark: true,
};

const DRACULA: Palette = Palette {
    bg: rgb(0x17, 0x14, 0x21),
    panel: rgb(0x1E, 0x1A, 0x2B),
    card: rgb(0x26, 0x21, 0x36),
    card_elevated: rgb(0x2E, 0x28, 0x42),
    field: rgb(0x14, 0x11, 0x19),
    bubble: rgb(0x2E, 0x28, 0x42),
    text: rgb(0xF2, 0xEC, 0xFF),
    dim: rgb(0x9D, 0x93, 0xB8),
    accent: rgb(0xFF, 0x79, 0xC6),
    structure: rgb(0x45, 0x3D, 0x61),
    on_accent: rgb(0x17, 0x0F, 0x1A),
    danger: rgb(0xFF, 0x55, 0x55),
    warn: rgb(0xF1, 0xFA, 0x8C),
    ok: rgb(0x50, 0xFA, 0x7B),
    info: rgb(0x8B, 0xE9, 0xFD),
    quad_teal: rgb(0x50, 0xFA, 0x7B),
    quad_gold: rgb(0xF1, 0xFA, 0x8C),
    quad_coral: rgb(0xFF, 0x55, 0x55),
    quad_violet: rgb(0xBD, 0x93, 0xF9),
    stripes: FIXED_STRIPES,
    dark: true,
};

const SOLARIZED: Palette = Palette {
    bg: rgb(0xFD, 0xF6, 0xE3),
    panel: rgb(0xEE, 0xE8, 0xD5),
    card: rgb(0xE4, 0xDD, 0xC8),
    card_elevated: rgb(0xDC, 0xD4, 0xBC),
    field: rgb(0xFF, 0xFD, 0xF5),
    bubble: rgb(0xDC, 0xD4, 0xBC),
    text: rgb(0x36, 0x40, 0x4A),
    dim: rgb(0x6C, 0x7A, 0x80),
    accent: rgb(0x26, 0x8B, 0xD2),
    structure: rgb(0xC9, 0xC0, 0xA6),
    on_accent: rgb(0xFD, 0xF6, 0xE3),
    danger: rgb(0xDC, 0x32, 0x2F),
    warn: rgb(0xB5, 0x89, 0x00),
    ok: rgb(0x85, 0x99, 0x00),
    info: rgb(0x2A, 0xA1, 0x98),
    quad_teal: rgb(0x2A, 0xA1, 0x98),
    quad_gold: rgb(0xB5, 0x89, 0x00),
    quad_coral: rgb(0xDC, 0x32, 0x2F),
    quad_violet: rgb(0x6C, 0x71, 0xC4),
    stripes: FIXED_STRIPES,
    dark: false,
};

const GRAPHITE: Palette = Palette {
    bg: rgb(0xF2, 0xF3, 0xF5),
    panel: rgb(0xE7, 0xE9, 0xEC),
    card: rgb(0xDF, 0xE1, 0xE5),
    card_elevated: rgb(0xD4, 0xD7, 0xDC),
    field: rgb(0xFF, 0xFF, 0xFF),
    bubble: rgb(0xD4, 0xD7, 0xDC),
    text: rgb(0x1C, 0x1F, 0x23),
    dim: rgb(0x5F, 0x66, 0x6E),
    accent: rgb(0x2F, 0x6F, 0xEB),
    structure: rgb(0xC2, 0xC6, 0xCC),
    on_accent: rgb(0xFF, 0xFF, 0xFF),
    danger: rgb(0xD1, 0x24, 0x2F),
    warn: rgb(0x9A, 0x67, 0x00),
    ok: rgb(0x1A, 0x7F, 0x37),
    info: rgb(0x09, 0x69, 0xDA),
    quad_teal: rgb(0x1A, 0x7F, 0x37),
    quad_gold: rgb(0x9A, 0x67, 0x00),
    quad_coral: rgb(0xD1, 0x24, 0x2F),
    quad_violet: rgb(0x82, 0x50, 0xDF),
    stripes: FIXED_STRIPES,
    dark: false,
};

pub fn palette_for(choice: ThemeChoice) -> Palette {
    match choice {
        ThemeChoice::AuraCircle => AURA_CIRCLE,
        ThemeChoice::Nature => NATURE,
        ThemeChoice::AtelierPaper => ATELIER_PAPER,
        ThemeChoice::CopperBasalt => COPPER_BASALT,
        ThemeChoice::KyotoVermilion => KYOTO_VERMILION,
        ThemeChoice::SaffronIndigo => SAFFRON_INDIGO,
        ThemeChoice::PorcelainCobalt => PORCELAIN_COBALT,
        ThemeChoice::EspressoRose => ESPRESSO_ROSE,
        ThemeChoice::ArcticLime => ARCTIC_LIME,
        ThemeChoice::PlumAmber => PLUM_AMBER,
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
static CURRENT: RwLock<Palette> = RwLock::new(AURA_CIRCLE);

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
#[allow(dead_code)]
pub fn card_elevated() -> Color32 {
    current().card_elevated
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
    let p = current();
    blend_rgb(p.card, p.accent, if p.dark { 0.14 } else { 0.10 })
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
pub fn quad_colors() -> [Color32; 4] {
    let p = current();
    [p.quad_teal, p.quad_gold, p.quad_coral, p.quad_violet]
}
#[allow(dead_code)]
pub fn is_dark() -> bool {
    current().dark
}

pub fn badge_fill(color: Color32) -> Color32 {
    let p = current();
    blend_rgb(p.card, color, if p.dark { 0.15 } else { 0.11 })
}

pub fn badge_stroke(color: Color32) -> Color32 {
    let p = current();
    blend_rgb(p.card, color, if p.dark { 0.42 } else { 0.36 })
}

fn blend_rgb(base: Color32, tint: Color32, t: f32) -> Color32 {
    let k = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| ((a as f32) * (1.0 - k) + (b as f32) * k).round() as u8;
    Color32::from_rgb(
        mix(base.r(), tint.r()),
        mix(base.g(), tint.g()),
        mix(base.b(), tint.b()),
    )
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
        blend_rgb(p.panel, Color32::WHITE, 0.08)
    } else {
        blend_rgb(p.panel, Color32::BLACK, 0.10)
    }
}

fn border_strong_for(p: Palette) -> Color32 {
    if p.dark {
        blend_rgb(p.panel, Color32::WHITE, 0.16)
    } else {
        blend_rgb(p.panel, Color32::BLACK, 0.20)
    }
}

/// Load crisp system proportional and monospace fonts ahead of egui's bundled
/// fallbacks (keeping egui's symbol/emoji fonts underneath so glyphs never
/// render as missing boxes). Safe on machines without these paths.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut changed = false;

    let sans_candidates = [
        "/usr/share/fonts/inter/Inter-Regular.ttf",
        "/usr/share/fonts/TTF/Inter-Regular.ttf",
        "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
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
    style.animation_time = 0.10;
    style.interaction.selectable_labels = true;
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

    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.override_text_color = None;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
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
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.noninteractive.rounding = rounding;

    v.widgets.inactive.bg_fill = p.card;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, subtle);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.rounding = rounding;
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = p.card_elevated;
    v.widgets.hovered.weak_bg_fill = p.card_elevated;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent.gamma_multiply(0.7));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.rounding = rounding;
    v.widgets.hovered.expansion = 0.4;

    v.widgets.active.bg_fill = p.field;
    v.widgets.active.weak_bg_fill = p.field;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.active.rounding = rounding;
    v.widgets.active.expansion = -1.8;

    v.widgets.open.bg_fill = p.card_elevated;
    v.widgets.open.weak_bg_fill = p.card_elevated;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.open.rounding = rounding;
    v.widgets.open.expansion = 0.0;

    ctx.set_visuals(v);
}

/// A four-stripe Aura spectrum bar, drawn to the given width.
#[allow(dead_code)]
pub fn stripes(ui: &mut egui::Ui, width: f32) {
    stripes_height(ui, width, 2.5);
}

/// A four-stripe Aura spectrum bar with explicit height (always fixed canonical hues).
pub fn stripes_height(ui: &mut egui::Ui, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let step = rect.width() / FIXED_STRIPES.len() as f32;
    let painter = ui.painter();
    for (i, color) in FIXED_STRIPES.iter().enumerate() {
        let min = egui::pos2(rect.min.x + step * i as f32, rect.min.y);
        let rounding = if i == 0 {
            Rounding {
                nw: 1.5,
                sw: 1.5,
                ne: 0.0,
                se: 0.0,
            }
        } else if i + 1 == FIXED_STRIPES.len() {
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

/// Paint the canonical Aura Circle orbital medallion inside `rect`.
///
/// When `working` is true, paints a smooth 12-dot 4-quadrant orbital sweep
/// around the rim at ~30 fps. When idle, requests zero repaints.
pub fn paint_aura_medallion(
    ui: &egui::Ui,
    rect: Rect,
    logo: Option<&egui::TextureHandle>,
    working: bool,
) {
    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.5;
    let p = current();

    match logo {
        Some(tex) => {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            let rim = if p.dark {
                Color32::from_rgba_unmultiplied(245, 239, 225, 42)
            } else {
                Color32::from_rgba_unmultiplied(29, 28, 20, 48)
            };
            painter.circle_stroke(center, radius, Stroke::new(1.0_f32, rim));
        }
        None => {
            // Procedural Aura Circle fallback (obsidian disc + 4 cardinal dots + ivory core).
            painter.circle_filled(center, radius, rgb(0x0E, 0x0E, 0x11));
            painter.circle_stroke(
                center,
                radius * 0.62,
                Stroke::new((radius * 0.10).max(1.2), p.quad_teal.gamma_multiply(0.85)),
            );
            let quads = [p.quad_teal, p.quad_gold, p.quad_coral, p.quad_violet];
            for (i, col) in quads.iter().enumerate() {
                let ang = -TAU * 0.25 + (i as f32) * (TAU * 0.25);
                let pt = center + Vec2::new(ang.cos(), ang.sin()) * (radius * 0.62);
                painter.circle_filled(pt, (radius * 0.14).max(2.0), *col);
            }
            painter.circle_filled(center, (radius * 0.16).max(2.0), rgb(0xF4, 0xE6, 0xD0));
        }
    }

    if working {
        let t = ui.input(|i| i.time) as f32;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        let quads = [p.quad_teal, p.quad_gold, p.quad_coral, p.quad_violet];
        let dots = 12usize;
        let orbit_r = radius + 3.2;
        for idx in 0..dots {
            let base_ang = (idx as f32 / dots as f32) * TAU + t * 1.9;
            let wave = ((base_ang - t * 3.2).cos() + 1.0) * 0.5;
            let col = quads[idx * quads.len() / dots];
            let alpha = 0.24 + wave * 0.72;
            let dot_r = 1.15 + wave * 1.15;
            let pos = center + Vec2::new(base_ang.cos(), base_ang.sin()) * orbit_r;
            painter.circle_filled(pos, dot_r, col.gamma_multiply(alpha));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: Color32) -> f32 {
        0.2126 * (c.r() as f32) + 0.7152 * (c.g() as f32) + 0.0722 * (c.b() as f32)
    }

    #[test]
    fn every_theme_is_distinct_legible_and_keeps_canonical_stripes() {
        let all = ThemeChoice::all();
        assert_eq!(all.len(), 19);
        for (i, choice) in all.iter().enumerate() {
            let p = palette_for(*choice);
            assert_eq!(p.dark, choice.is_dark(), "{choice:?} dark flag mismatch");
            assert_eq!(p.stripes, FIXED_STRIPES, "{choice:?} must keep fixed Aura stripes");
            assert_ne!(p.text, p.bg, "{choice:?} text matches its background");
            assert_ne!(p.accent, p.bg, "{choice:?} accent vanishes");
            // Legibility: dark themes must have light text on dark canvas, light themes inverse.
            if p.dark {
                assert!(
                    luma(p.text) - luma(p.bg) > 150.0,
                    "{choice:?} insufficient dark contrast"
                );
            } else {
                assert!(
                    luma(p.bg) - luma(p.text) > 150.0,
                    "{choice:?} insufficient light contrast"
                );
            }
            for (j, other) in all.iter().enumerate() {
                if i != j {
                    assert_ne!(
                        p,
                        palette_for(*other),
                        "{choice:?} duplicates {other:?}"
                    );
                }
            }
        }
        // All four fixed stripes are unique.
        for (i, a) in FIXED_STRIPES.iter().enumerate() {
            for (j, b) in FIXED_STRIPES.iter().enumerate() {
                if i != j {
                    assert_ne!(a, b);
                }
            }
        }
    }

    #[test]
    fn accessors_track_the_applied_theme() {
        let ctx = egui::Context::default();
        apply(&ctx, ThemeChoice::Dracula);
        assert_eq!(text(), DRACULA.text);
        apply(&ctx, ThemeChoice::AtelierPaper);
        assert_eq!(text(), ATELIER_PAPER.text);
        assert_eq!(accent(), ATELIER_PAPER.accent);
        assert!(!is_dark());
        apply(&ctx, ThemeChoice::AuraCircle);
        assert_eq!(text(), AURA_CIRCLE.text);
        assert!(is_dark());
    }
}
