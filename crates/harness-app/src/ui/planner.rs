//! Plan Studio — tactile drafting sheet, n8n-style node graph, freehand ink,
//! topological plan compiler, and written + voice briefing dispatcher
//! (Mattermost, Telegram, Aura Chat, and PTY Terminal).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::theme;
use crate::ui;

// ─────────────────────────────────────────────────────────────────────────────
// Domain & Persistence Types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SheetSurface {
    #[default]
    WarmPaper,
    Studio,
    Blueprint,
}

impl SheetSurface {
    pub fn label(self) -> &'static str {
        match self {
            SheetSurface::WarmPaper => "Paper",
            SheetSurface::Studio => "Studio",
            SheetSurface::Blueprint => "Blueprint",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NodeKind {
    Goal,
    #[default]
    Step,
    Agent,
    Service,
    Decision,
    Note,
}

impl NodeKind {
    pub fn badge(self) -> &'static str {
        match self {
            NodeKind::Goal => "GOAL",
            NodeKind::Step => "STEP",
            NodeKind::Agent => "AGENT",
            NodeKind::Service => "API / SVC",
            NodeKind::Decision => "GATE",
            NodeKind::Note => "NOTE",
        }
    }

    pub fn next(self) -> Self {
        match self {
            NodeKind::Goal => NodeKind::Step,
            NodeKind::Step => NodeKind::Agent,
            NodeKind::Agent => NodeKind::Service,
            NodeKind::Service => NodeKind::Decision,
            NodeKind::Decision => NodeKind::Note,
            NodeKind::Note => NodeKind::Goal,
        }
    }

    pub fn default_color_idx(self) -> u8 {
        match self {
            NodeKind::Goal => 0,     // Sage
            NodeKind::Step => 1,     // Cobalt
            NodeKind::Agent => 2,    // Amber
            NodeKind::Service => 4,  // Violet
            NodeKind::Decision => 3, // Coral
            NodeKind::Note => 5,     // Ink
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NodeStatus {
    #[default]
    Todo,
    NextUp,
    Ready,
}

impl NodeStatus {
    pub fn glyph(self) -> &'static str {
        match self {
            NodeStatus::Todo => "○ Todo",
            NodeStatus::NextUp => "◐ Focus",
            NodeStatus::Ready => "● Ready",
        }
    }

    pub fn next(self) -> Self {
        match self {
            NodeStatus::Todo => NodeStatus::NextUp,
            NodeStatus::NextUp => NodeStatus::Ready,
            NodeStatus::Ready => NodeStatus::Todo,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanNode {
    pub id: u64,
    pub kind: NodeKind,
    pub title: String,
    pub body: String,
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub color_idx: u8,
    #[serde(default)]
    pub status: NodeStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanEdge {
    pub id: u64,
    pub from: u64,
    pub to: u64,
    #[serde(default)]
    pub label: String,
    pub color_idx: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SketchStroke {
    pub points: Vec<[f32; 2]>,
    pub color_idx: u8,
    pub width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    ZoneRect,
    Arrow,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SketchShape {
    pub id: u64,
    pub kind: ShapeKind,
    pub start: [f32; 2],
    pub end: [f32; 2],
    #[serde(default)]
    pub label: String,
    pub color_idx: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanBoard {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub surface: SheetSurface,
    pub nodes: Vec<PlanNode>,
    pub edges: Vec<PlanEdge>,
    pub strokes: Vec<SketchStroke>,
    #[serde(default)]
    pub shapes: Vec<SketchShape>,
    pub pan: [f32; 2],
    pub zoom: f32,
    pub next_id: u64,
}

impl Default for PlanBoard {
    fn default() -> Self {
        Self {
            id: "main-plan".to_string(),
            title: "Architecture & Flow".to_string(),
            surface: SheetSurface::WarmPaper,
            nodes: Vec::new(),
            edges: Vec::new(),
            strokes: Vec::new(),
            shapes: Vec::new(),
            pan: [40.0, 40.0],
            zoom: 1.0,
            next_id: 1,
        }
    }
}

impl PlanBoard {
    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.strokes.is_empty() && self.shapes.is_empty()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tools, Palette & Actions
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlanTool {
    #[default]
    Select,
    AddNode,
    Pen,
    Zone,
    Arrow,
    Eraser,
}

impl PlanTool {
    pub const ALL: [(PlanTool, &'static str, &'static str); 6] = [
        (PlanTool::Select, "↖ Move", "Select, drag & wire nodes (V) · Space+drag or middle-mouse pans"),
        (PlanTool::AddNode, "+ Node", "Click anywhere on the sheet to drop a connected flow card (N)"),
        (PlanTool::Pen, "/ Ink", "Freehand sketching on the drafting sheet (P)"),
        (PlanTool::Zone, "[ ] Zone", "Drag to frame an architecture boundary or swimlane (R)"),
        (PlanTool::Arrow, "↗ Arrow", "Drag to sketch a quick callout arrow (A)"),
        (PlanTool::Eraser, "✕ Erase", "Click any stroke, wire, zone, or node to remove it (E)"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DispatchTarget {
    #[default]
    Mattermost,
    Telegram,
    Both,
}

impl DispatchTarget {
    pub fn label(self) -> &'static str {
        match self {
            DispatchTarget::Mattermost => "Mattermost (#agents)",
            DispatchTarget::Telegram => "Telegram",
            DispatchTarget::Both => "Mattermost + Telegram",
        }
    }

    pub fn next(self) -> Self {
        match self {
            DispatchTarget::Mattermost => DispatchTarget::Telegram,
            DispatchTarget::Telegram => DispatchTarget::Both,
            DispatchTarget::Both => DispatchTarget::Mattermost,
        }
    }
}

pub enum PlannerAction {
    None,
    /// Toggle the embedded PTY terminal drawer directly beneath Plan Studio.
    ToggleTerminal,
    /// Send compiled Markdown plan into Aura Harness Chat composer (and focus Chat).
    SendToChat(String),
    /// Paste compiled plan or command into the PTY terminal.
    SendToTerminal(String),
    /// Play spoken voice preview locally via `harness_core::voice`.
    PreviewVoice(String),
    /// Dispatch written Markdown + optional ElevenLabs voice note to Mattermost/Telegram.
    Dispatch {
        target: DispatchTarget,
        title: String,
        markdown: String,
        spoken_script: String,
        include_written: bool,
        include_voice: bool,
    },
}

pub struct DispatchReport {
    pub ok: bool,
    pub message: String,
}

pub struct PlannerState {
    pub board: PlanBoard,
    pub available_boards: Vec<(String, String)>, // (id, title)
    pub tool: PlanTool,
    pub active_color: u8,
    pub stroke_width: f32,
    pub snap_to_grid: bool,
    pub animate_pulses: bool,
    pub show_spec_drawer: bool,

    // Dispatch options
    pub dispatch_target: DispatchTarget,
    pub include_written: bool,
    pub include_voice: bool,
    pub dispatching: bool,
    pub banner: Option<(bool, String)>,
    pub dispatch_rx: Option<std_mpsc::Receiver<DispatchReport>>,

    // Interactive state
    pub selected_node: Option<u64>,
    pub selected_edge: Option<u64>,
    pub editing_node: Option<u64>,
    dragging_node: Option<(u64, egui::Vec2)>,
    panning_canvas: bool,
    resizing_node: Option<(u64, egui::Vec2, [f32; 2])>,
    wiring_from: Option<u64>,
    active_stroke: Option<SketchStroke>,
    active_shape: Option<SketchShape>,
    undo_stack: Vec<PlanBoard>,
    redo_stack: Vec<PlanBoard>,
    dirty_save: bool,
}

impl Default for PlannerState {
    fn default() -> Self {
        let mut s = Self {
            board: PlanBoard::default(),
            available_boards: Vec::new(),
            tool: PlanTool::Select,
            active_color: 0,
            stroke_width: 2.6,
            snap_to_grid: true,
            animate_pulses: true,
            show_spec_drawer: false,
            dispatch_target: DispatchTarget::Mattermost,
            include_written: true,
            include_voice: true,
            dispatching: false,
            banner: None,
            dispatch_rx: None,
            selected_node: None,
            selected_edge: None,
            editing_node: None,
            dragging_node: None,
            panning_canvas: false,
            resizing_node: None,
            wiring_from: None,
            active_stroke: None,
            active_shape: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty_save: false,
        };
        s.load_initial();
        s
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Palette & Surface Colors
// ─────────────────────────────────────────────────────────────────────────────

struct SheetColors {
    canvas: egui::Color32,
    dot: egui::Color32,
    card_bg: egui::Color32,
    card_border: egui::Color32,
    ink_primary: egui::Color32,
    ink_secondary: egui::Color32,
    ink_muted: egui::Color32,
    is_light_sheet: bool,
}

fn sheet_colors(surface: SheetSurface) -> SheetColors {
    match surface {
        SheetSurface::WarmPaper => SheetColors {
            canvas: egui::Color32::from_rgb(245, 239, 228),      // #F5EFE4 warm architect vellum
            dot: egui::Color32::from_rgb(214, 204, 187),         // subtle drafting dot
            card_bg: egui::Color32::from_rgb(252, 249, 242),     // elevated vellum card
            card_border: egui::Color32::from_rgba_unmultiplied(45, 38, 28, 38),
            ink_primary: egui::Color32::from_rgb(31, 29, 26),    // #1F1D1A deep charcoal
            ink_secondary: egui::Color32::from_rgb(82, 76, 67),
            ink_muted: egui::Color32::from_rgb(132, 123, 110),
            is_light_sheet: true,
        },
        SheetSurface::Blueprint => SheetColors {
            canvas: egui::Color32::from_rgb(13, 24, 40),         // #0D1828 deep blueprint
            dot: egui::Color32::from_rgba_unmultiplied(92, 148, 218, 42),
            card_bg: egui::Color32::from_rgb(20, 35, 58),
            card_border: egui::Color32::from_rgba_unmultiplied(125, 178, 245, 52),
            ink_primary: egui::Color32::from_rgb(232, 241, 252),
            ink_secondary: egui::Color32::from_rgb(172, 196, 226),
            ink_muted: egui::Color32::from_rgb(116, 146, 184),
            is_light_sheet: false,
        },
        SheetSurface::Studio => {
            let dark = theme::is_dark();
            SheetColors {
                canvas: theme::bg(),
                dot: if dark {
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                } else {
                    egui::Color32::from_rgba_unmultiplied(0, 0, 0, 26)
                },
                card_bg: theme::card(),
                card_border: theme::border_strong(),
                ink_primary: theme::text(),
                ink_secondary: theme::text_secondary(),
                ink_muted: theme::dim(),
                is_light_sheet: !dark,
            }
        }
    }
}

pub fn swatch_color(idx: u8, light_sheet: bool) -> egui::Color32 {
    match (idx % 6, light_sheet) {
        (0, true) => egui::Color32::from_rgb(45, 118, 66),   // Forest Sage
        (0, false) => egui::Color32::from_rgb(142, 204, 132),
        (1, true) => egui::Color32::from_rgb(31, 98, 176),   // Blueprint Cobalt
        (1, false) => egui::Color32::from_rgb(98, 168, 238),
        (2, true) => egui::Color32::from_rgb(184, 112, 18),  // Warm Ochre / Amber
        (2, false) => egui::Color32::from_rgb(235, 176, 78),
        (3, true) => egui::Color32::from_rgb(186, 56, 50),   // Vermilion Coral
        (3, false) => egui::Color32::from_rgb(232, 110, 104),
        (4, true) => egui::Color32::from_rgb(108, 72, 174),  // Plum Violet
        (4, false) => egui::Color32::from_rgb(176, 144, 232),
        (_, true) => egui::Color32::from_rgb(42, 39, 35),    // Charcoal Ink
        (_, false) => egui::Color32::from_rgb(220, 224, 220),
    }
}

const SWATCH_NAMES: [&str; 6] = ["Sage", "Cobalt", "Amber", "Coral", "Violet", "Ink"];

// ─────────────────────────────────────────────────────────────────────────────
// Persistence & Blueprints
// ─────────────────────────────────────────────────────────────────────────────

fn plans_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".aura").join("harness-plans")
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("plan-{}", chrono::Local::now().format("%H%M%S"))
    } else {
        trimmed
    }
}

impl PlannerState {
    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 40 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.board.clone());
        self.redo_stack.clear();
        self.dirty_save = true;
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.board.clone());
            self.board = prev;
            self.save_current();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.board.clone());
            self.board = next;
            self.save_current();
        }
    }

    fn load_initial(&mut self) {
        let dir = plans_dir();
        let _ = std::fs::create_dir_all(&dir);
        self.refresh_board_list();
        let default_path = dir.join("main-plan.json");
        if let Ok(raw) = std::fs::read_to_string(&default_path) {
            if let Ok(b) = serde_json::from_str::<PlanBoard>(&raw) {
                self.board = b;
                return;
            }
        }
        if let Some((first_id, _)) = self.available_boards.first().cloned() {
            self.load_board(&first_id);
        }
    }

    pub fn refresh_board_list(&mut self) {
        let dir = plans_dir();
        let mut list = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        if let Ok(b) = serde_json::from_str::<PlanBoard>(&raw) {
                            list.push((b.id, b.title));
                        }
                    }
                }
            }
        }
        list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        self.available_boards = list;
    }

    pub fn save_current(&mut self) {
        let dir = plans_dir();
        let _ = std::fs::create_dir_all(&dir);
        if self.board.id.trim().is_empty() {
            self.board.id = slugify(&self.board.title);
        }
        let path = dir.join(format!("{}.json", self.board.id));
        if let Ok(json) = serde_json::to_string_pretty(&self.board) {
            let _ = std::fs::write(path, json);
        }
        self.dirty_save = false;
        self.refresh_board_list();
    }

    pub fn load_board(&mut self, id: &str) {
        let path = plans_dir().join(format!("{id}.json"));
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(b) = serde_json::from_str::<PlanBoard>(&raw) {
                self.board = b;
                self.selected_node = None;
                self.selected_edge = None;
                self.undo_stack.clear();
                self.redo_stack.clear();
            }
        }
    }

    pub fn new_board(&mut self, title: &str) {
        self.save_current();
        let mut b = PlanBoard::default();
        b.title = title.to_string();
        b.id = format!("{}-{}", slugify(title), chrono::Local::now().format("%m%d-%H%M"));
        self.board = b;
        self.selected_node = None;
        self.selected_edge = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.save_current();
    }

    pub fn load_template(&mut self, kind: &str) {
        self.push_undo();
        self.board.nodes.clear();
        self.board.edges.clear();
        self.board.shapes.clear();
        self.board.pan = [60.0, 60.0];
        self.board.zoom = 1.0;

        match kind {
            "agent_pipeline" => {
                self.board.title = "Agent Swarm Pipeline".to_string();
                let g = self.add_node_raw(NodeKind::Goal, "User Brief", "Define target outcome & constraints", [40.0, 140.0]);
                let r = self.add_node_raw(NodeKind::Agent, "Research Scout", "Map files, APIs & edge cases", [310.0, 50.0]);
                let b = self.add_node_raw(NodeKind::Agent, "Builder Agent", "Implement core modules & UI", [310.0, 230.0]);
                let v = self.add_node_raw(NodeKind::Decision, "Verify & Test Gate", "cargo test + visual sanity check", [590.0, 140.0]);
                let d = self.add_node_raw(NodeKind::Step, "Ship & Notify", "Install binary + send Mattermost recap", [860.0, 140.0]);
                self.connect_nodes(g, r, "context");
                self.connect_nodes(g, b, "spec");
                self.connect_nodes(r, b, "findings");
                self.connect_nodes(b, v, "PR / diff");
                self.connect_nodes(v, d, "green");
            }
            "feature_spec" => {
                self.board.title = "Feature Architecture".to_string();
                let z_id = self.board.alloc_id();
                self.board.shapes.push(SketchShape {
                    id: z_id,
                    kind: ShapeKind::ZoneRect,
                    start: [280.0, 20.0],
                    end: [810.0, 360.0],
                    label: "Core Implementation Boundary".to_string(),
                    color_idx: 1,
                });
                let g = self.add_node_raw(NodeKind::Goal, "Core Outcome", "What must feel effortless for the user?", [30.0, 145.0]);
                let ui_n = self.add_node_raw(NodeKind::Step, "Interactive Surface", "Layout, states, keyboard shortcuts", [310.0, 65.0]);
                let svc = self.add_node_raw(NodeKind::Service, "Data & Persistence", "Local state, async I/O & endpoints", [310.0, 225.0]);
                let ship = self.add_node_raw(NodeKind::Decision, "Polish & Ship", "Zero warnings, crisp edge states", [575.0, 145.0]);
                self.connect_nodes(g, ui_n, "");
                self.connect_nodes(g, svc, "");
                self.connect_nodes(ui_n, ship, "");
                self.connect_nodes(svc, ship, "");
            }
            "bug_hunt" => {
                self.board.title = "Root-Cause Investigation".to_string();
                let sym = self.add_node_raw(NodeKind::Goal, "Observed Symptom", "Exact failure mode & logs", [40.0, 140.0]);
                let h1 = self.add_node_raw(NodeKind::Decision, "Hypothesis A", "Race condition / timing", [310.0, 55.0]);
                let h2 = self.add_node_raw(NodeKind::Decision, "Hypothesis B", "Config / protocol mismatch", [310.0, 225.0]);
                let fix = self.add_node_raw(NodeKind::Step, "Minimal Surgical Fix", "Fix root cause + regression test", [590.0, 140.0]);
                self.connect_nodes(sym, h1, "check logs");
                self.connect_nodes(sym, h2, "repro");
                self.connect_nodes(h1, fix, "confirmed");
                self.connect_nodes(h2, fix, "confirmed");
            }
            _ => {}
        }
        self.save_current();
    }

    fn add_node_raw(&mut self, kind: NodeKind, title: &str, body: &str, pos: [f32; 2]) -> u64 {
        let id = self.board.alloc_id();
        self.board.nodes.push(PlanNode {
            id,
            kind,
            title: title.to_string(),
            body: body.to_string(),
            pos,
            size: [215.0, 108.0],
            color_idx: kind.default_color_idx(),
            status: if kind == NodeKind::Goal { NodeStatus::NextUp } else { NodeStatus::Todo },
        });
        id
    }

    fn connect_nodes(&mut self, from: u64, to: u64, label: &str) {
        if from == to || self.board.edges.iter().any(|e| e.from == from && e.to == to) {
            return;
        }
        let color_idx = self
            .board
            .nodes
            .iter()
            .find(|n| n.id == from)
            .map(|n| n.color_idx)
            .unwrap_or(self.active_color);
        let id = self.board.alloc_id();
        self.board.edges.push(PlanEdge {
            id,
            from,
            to,
            label: label.to_string(),
            color_idx,
        });
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Topological Plan Compiler (Markdown + Voice Briefing Script)
    // ─────────────────────────────────────────────────────────────────────────

    pub fn compile_markdown(&self) -> String {
        let b = &self.board;
        let mut out = String::new();
        out.push_str(&format!("# Plan: {}\n\n", b.title.trim()));

        if b.is_empty() {
            out.push_str("_Blank sheet — add nodes or sketch flows to compile an execution plan._\n");
            return out;
        }

        let ordered = self.topological_nodes();
        let node_map: BTreeMap<u64, &PlanNode> = b.nodes.iter().map(|n| (n.id, n)).collect();

        // 1. Goals
        let goals: Vec<&PlanNode> = ordered.iter().copied().filter(|n| n.kind == NodeKind::Goal).collect();
        if !goals.is_empty() {
            out.push_str("## Goals\n");
            for g in goals {
                out.push_str(&format!("- **{}**", g.title.trim()));
                if !g.body.trim().is_empty() {
                    out.push_str(&format!(" — {}", g.body.trim().replace('\n', " ")));
                }
                out.push('\n');
            }
            out.push('\n');
        }

        // 2. Architecture Flow (edges)
        if !b.edges.is_empty() {
            out.push_str("## Connected Flow\n");
            for e in &b.edges {
                if let (Some(src), Some(dst)) = (node_map.get(&e.from), node_map.get(&e.to)) {
                    if e.label.trim().is_empty() {
                        out.push_str(&format!(
                            "- `[{}] {}` ──▶ `[{}] {}`\n",
                            src.kind.badge(),
                            src.title.trim(),
                            dst.kind.badge(),
                            dst.title.trim()
                        ));
                    } else {
                        out.push_str(&format!(
                            "- `[{}] {}` ──(*{}*)──▶ `[{}] {}`\n",
                            src.kind.badge(),
                            src.title.trim(),
                            e.label.trim(),
                            dst.kind.badge(),
                            dst.title.trim()
                        ));
                    }
                }
            }
            out.push('\n');
        }

        // 3. Ordered Execution Steps
        let steps: Vec<&PlanNode> = ordered
            .iter()
            .copied()
            .filter(|n| !matches!(n.kind, NodeKind::Goal | NodeKind::Note))
            .collect();
        if !steps.is_empty() {
            out.push_str("## Execution Steps\n");
            for (idx, n) in steps.iter().enumerate() {
                let check = match n.status {
                    NodeStatus::Ready => "[x]",
                    NodeStatus::NextUp => "[-]",
                    NodeStatus::Todo => "[ ]",
                };
                out.push_str(&format!(
                    "{}. {} **[{}] {}** ({})\n",
                    idx + 1,
                    check,
                    n.kind.badge(),
                    n.title.trim(),
                    n.status.glyph()
                ));
                if !n.body.trim().is_empty() {
                    for line in n.body.trim().lines() {
                        out.push_str(&format!("   - {}\n", line.trim()));
                    }
                }
            }
            out.push('\n');
        }

        // 4. Zones & Notes
        let notes: Vec<&PlanNode> = ordered.iter().copied().filter(|n| n.kind == NodeKind::Note).collect();
        let zones: Vec<&SketchShape> = b
            .shapes
            .iter()
            .filter(|s| s.kind == ShapeKind::ZoneRect && !s.label.trim().is_empty())
            .collect();
        if !notes.is_empty() || !zones.is_empty() || !b.strokes.is_empty() {
            out.push_str("## Context & Sketch Notes\n");
            for z in zones {
                out.push_str(&format!("- **BoundaryZone:** {}\n", z.label.trim()));
            }
            for n in notes {
                out.push_str(&format!(
                    "- **{}:** {}\n",
                    n.title.trim(),
                    n.body.trim().replace('\n', " ")
                ));
            }
            if !b.strokes.is_empty() {
                out.push_str(&format!(
                    "- _Includes {} freehand ink annotation stroke(s) on board `{}`._\n",
                    b.strokes.len(),
                    b.id
                ));
            }
        }

        out
    }

    pub fn compile_spoken_briefing(&self) -> String {
        let b = &self.board;
        if b.nodes.is_empty() {
            return format!(
                "Here is the plan for {}. We have {} sketched annotations on the sheet and are ready to flesh out the steps.",
                b.title.trim(),
                b.strokes.len() + b.shapes.len()
            );
        }

        let ordered = self.topological_nodes();
        let goals: Vec<&str> = ordered
            .iter()
            .filter(|n| n.kind == NodeKind::Goal)
            .map(|n| n.title.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let steps: Vec<String> = ordered
            .iter()
            .filter(|n| !matches!(n.kind, NodeKind::Goal | NodeKind::Note))
            .map(|n| {
                if n.body.trim().is_empty() {
                    n.title.trim().to_string()
                } else {
                    format!("{}, where we {}", n.title.trim(), n.body.lines().next().unwrap_or("").trim())
                }
            })
            .collect();

        let mut speech = format!("Here is our plan for {}. ", b.title.trim());
        if !goals.is_empty() {
            speech.push_str(&format!("The main goal is {}. ", goals.join(" and ")));
        }
        if !steps.is_empty() {
            let preview: Vec<String> = steps.iter().take(5).cloned().collect();
            speech.push_str(&format!(
                "We have {} connected steps in sequence: {}. ",
                steps.len(),
                preview.join("; then ")
            ));
        }
        let focus_cnt = b.nodes.iter().filter(|n| n.status == NodeStatus::NextUp).count();
        if focus_cnt > 0 {
            speech.push_str(&format!(
                "{} item{} marked as immediate focus so we can jump right in.",
                focus_cnt,
                if focus_cnt == 1 { " is" } else { "s are" }
            ));
        } else {
            speech.push_str("Everything is mapped out and ready to build.");
        }
        speech
    }

    fn topological_nodes(&self) -> Vec<&PlanNode> {
        let b = &self.board;
        let mut indeg: BTreeMap<u64, usize> = b.nodes.iter().map(|n| (n.id, 0)).collect();
        let mut adj: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in &b.edges {
            if indeg.contains_key(&e.from) && indeg.contains_key(&e.to) {
                adj.entry(e.from).or_default().push(e.to);
                *indeg.entry(e.to).or_default() += 1;
            }
        }
        let node_by_id: BTreeMap<u64, &PlanNode> = b.nodes.iter().map(|n| (n.id, n)).collect();
        let mut q: VecDeque<u64> = indeg
            .iter()
            .filter(|(_, &d)| d == 0)
            .map(|(&id, _)| id)
            .collect();
        let mut visited = BTreeSet::new();
        let mut out = Vec::new();

        while let Some(id) = q.pop_front() {
            if !visited.insert(id) {
                continue;
            }
            if let Some(&n) = node_by_id.get(&id) {
                out.push(n);
            }
            if let Some(nexts) = adj.get(&id) {
                for &nx in nexts {
                    if let Some(d) = indeg.get_mut(&nx) {
                        *d = d.saturating_sub(1);
                        if *d == 0 {
                            q.push_back(nx);
                        }
                    }
                }
            }
        }
        // Any remaining cycle nodes in visual left-to-right order
        let mut rest: Vec<&PlanNode> = b.nodes.iter().filter(|n| !visited.contains(&n.id)).collect();
        rest.sort_by(|a, b| a.pos[0].partial_cmp(&b.pos[0]).unwrap_or(std::cmp::Ordering::Equal));
        out.extend(rest);
        out
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// UI Rendering
// ─────────────────────────────────────────────────────────────────────────────

pub fn show(
    ui: &mut egui::Ui,
    state: &mut PlannerState,
    workspace_dir: &Path,
    terminal_open: bool,
    term_focused: bool,
) -> PlannerAction {
    let mut action = PlannerAction::None;

    // Drain finished background dispatch reports
    if let Some(rx) = &state.dispatch_rx {
        if let Ok(rep) = rx.try_recv() {
            state.dispatching = false;
            state.banner = Some((rep.ok, rep.message));
            state.dispatch_rx = None;
        }
    }

    // Escape exits inline node text editing cleanly back to grab-anywhere mode
    if state.editing_node.is_some() && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        state.editing_node = None;
    }

    // Keyboard shortcuts when no text input or terminal is actively focused
    let any_text_focused = term_focused || ui.ctx().memory(|m| m.focused().is_some());
    if !any_text_focused {
        ui.ctx().input(|i| {
            if i.modifiers.command && i.key_pressed(egui::Key::Z) {
                if i.modifiers.shift {
                    state.redo();
                } else {
                    state.undo();
                }
            } else if i.modifiers.command && i.key_pressed(egui::Key::Y) {
                state.redo();
            } else if !i.modifiers.command && !i.modifiers.alt {
                if i.key_pressed(egui::Key::V) {
                    state.tool = PlanTool::Select;
                } else if i.key_pressed(egui::Key::N) {
                    state.tool = PlanTool::AddNode;
                } else if i.key_pressed(egui::Key::P) {
                    state.tool = PlanTool::Pen;
                } else if i.key_pressed(egui::Key::R) {
                    state.tool = PlanTool::Zone;
                } else if i.key_pressed(egui::Key::A) {
                    state.tool = PlanTool::Arrow;
                } else if i.key_pressed(egui::Key::E) {
                    state.tool = PlanTool::Eraser;
                } else if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    if let Some(nid) = state.selected_node.take() {
                        state.push_undo();
                        state.board.nodes.retain(|n| n.id != nid);
                        state.board.edges.retain(|e| e.from != nid && e.to != nid);
                    } else if let Some(eid) = state.selected_edge.take() {
                        state.push_undo();
                        state.board.edges.retain(|e| e.id != eid);
                    }
                }
            }
        });
    }

    // 1. Top Atelier Control Bar (2 crisp non-overlapping rows)
    egui::TopBottomPanel::top("planner-atelier-bar")
        .frame(
            egui::Frame::none()
                .fill(theme::panel())
                .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                .inner_margin(egui::Margin::symmetric(12.0, 6.0)),
        )
        .show_inside(ui, |ui| {
            // Row 1: Right-hand dispatch & surface pills allocated FIRST so left board title never collides
            let row1_w = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(row1_w, 26.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if ui::clickable_pill(
                        ui,
                        if terminal_open { ">_ Terminal (On)" } else { ">_ Terminal" },
                        theme::info(),
                        terminal_open,
                    )
                    .on_hover_text("Open or hide live terminal right below the planning sheet (install tools, inspect repo, run checks)")
                    .clicked()
                    {
                        action = PlannerAction::ToggleTerminal;
                    }

                    if ui::clickable_pill(
                        ui,
                        if state.show_spec_drawer { "≡ Hide Spec" } else { "≡ Spec & Share" },
                        theme::accent(),
                        state.show_spec_drawer,
                    )
                    .on_hover_text("Open compiled Markdown spec, voice briefing preview & Mattermost/Telegram dispatch")
                    .clicked()
                    {
                        state.show_spec_drawer = !state.show_spec_drawer;
                    }

                    if ui::clickable_pill(ui, "⚡ Build in Chat", theme::ok(), false)
                        .on_hover_text("Compile this visual plan into structured steps and send straight to Aura Chat")
                        .clicked()
                    {
                        let md = state.compile_markdown();
                        action = PlannerAction::SendToChat(format!(
                            "Execute the following architecture & implementation plan step-by-step:\n\n{md}"
                        ));
                    }

                    ui.separator();

                    for surf in [SheetSurface::Blueprint, SheetSurface::Studio, SheetSurface::WarmPaper] {
                        if ui::clickable_pill(
                            ui,
                            surf.label(),
                            theme::dim(),
                            state.board.surface == surf,
                        )
                        .on_hover_text("Switch drafting sheet material")
                        .clicked()
                        {
                            state.board.surface = surf;
                            state.dirty_save = true;
                        }
                    }

                    let remain = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(remain, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            egui::ComboBox::from_id_salt("plan-board-picker")
                                .selected_text(format!("◆ {}", truncate_str(&state.board.title, 18)))
                                .width(156.0)
                                .show_ui(ui, |ui| {
                                    let boards = state.available_boards.clone();
                                    for (bid, btitle) in boards {
                                        let selected = bid == state.board.id;
                                        if ui.selectable_label(selected, &btitle).clicked() {
                                            state.save_current();
                                            state.load_board(&bid);
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("+ New Blank Sheet").clicked() {
                                        state.new_board("Untitled Plan");
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("⚡ Load: Agent Swarm Pipeline").clicked() {
                                        state.load_template("agent_pipeline");
                                        ui.close_menu();
                                    }
                                    if ui.button("◆ Load: Feature Architecture").clicked() {
                                        state.load_template("feature_spec");
                                        ui.close_menu();
                                    }
                                    if ui.button("! Load: Root-Cause Hunt").clicked() {
                                        state.load_template("bug_hunt");
                                        ui.close_menu();
                                    }
                                });

                            let title_w = (ui.available_width() - 8.0).clamp(80.0, 180.0);
                            let title_edit = egui::TextEdit::singleline(&mut state.board.title)
                                .desired_width(title_w)
                                .hint_text(egui::RichText::new("Plan title…").color(theme::dim().gamma_multiply(0.45)))
                                .font(egui::FontId::proportional(12.5));
                            if ui.add(title_edit).changed() {
                                state.dirty_save = true;
                            }
                        },
                    );
                },
            );

            ui.add_space(4.0);

            // Row 2: Tools + 6 Color Swatches + Stroke Width + Undo / Redo / Reset Zoom
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                for (tool, label, tip) in PlanTool::ALL {
                    if ui::clickable_pill(ui, label, theme::text_secondary(), state.tool == tool)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        state.tool = tool;
                    }
                }

                ui.separator();

                let is_light = matches!(state.board.surface, SheetSurface::WarmPaper)
                    || (state.board.surface == SheetSurface::Studio && !theme::is_dark());
                for idx in 0..6u8 {
                    let c = swatch_color(idx, is_light);
                    let active = state.active_color == idx;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("Ink: {}", SWATCH_NAMES[idx as usize]));
                    ui.painter().circle_filled(r.center(), if active { 7.2 } else { 5.8 }, c);
                    if active {
                        ui.painter().circle_stroke(
                            r.center(),
                            8.6,
                            egui::Stroke::new(1.5_f32, theme::text()),
                        );
                    }
                    if resp.clicked() {
                        state.active_color = idx;
                        if let Some(nid) = state.selected_node {
                            if let Some(n) = state.board.nodes.iter_mut().find(|n| n.id == nid) {
                                n.color_idx = idx;
                                state.dirty_save = true;
                            }
                        }
                    }
                }

                if matches!(state.tool, PlanTool::Pen | PlanTool::Arrow | PlanTool::Zone) {
                    let w_lbl = if state.stroke_width < 2.0 {
                        "Fine"
                    } else if state.stroke_width < 3.6 {
                        "Med"
                    } else {
                        "Bold"
                    };
                    if ui::ghost_button(ui, w_lbl)
                        .on_hover_text("Cycle pen thickness")
                        .clicked()
                    {
                        state.stroke_width = if state.stroke_width < 2.0 {
                            2.6
                        } else if state.stroke_width < 3.6 {
                            4.5
                        } else {
                            1.5
                        };
                    }
                }

                ui.separator();

                if ui::ghost_button(ui, "Undo")
                    .on_hover_text("Undo (Ctrl+Z)")
                    .clicked()
                {
                    state.undo();
                }
                if ui::ghost_button(ui, "Redo")
                    .on_hover_text("Redo (Ctrl+Y)")
                    .clicked()
                {
                    state.redo();
                }
                if ui::ghost_button(ui, "100%")
                    .on_hover_text("Reset zoom & center sheet")
                    .clicked()
                {
                    state.board.zoom = 1.0;
                    state.board.pan = [40.0, 40.0];
                    state.dirty_save = true;
                }
            });

            // Status / Dispatch feedback banner
            if let Some((ok, msg)) = state.banner.clone() {
                ui.add_space(4.0);
                let col = if ok { theme::ok() } else { theme::danger() };
                let mut clear_banner = false;
                egui::Frame::none()
                    .fill(theme::badge_fill(col))
                    .stroke(egui::Stroke::new(1.0_f32, theme::badge_stroke(col)))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&msg).color(col).size(11.5));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    clear_banner = true;
                                }
                            });
                        });
                    });
                if clear_banner {
                    state.banner = None;
                }
            }
        });

    // 2. Collapsible Right Spec & Communicator Dispatch Drawer
    if state.show_spec_drawer {
        egui::SidePanel::right("planner-spec-drawer")
            .resizable(true)
            .default_width(340.0)
            .width_range(280.0..=520.0)
            .frame(
                egui::Frame::none()
                    .fill(theme::panel())
                    .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
            )
            .show_inside(ui, |ui| {
                let md = state.compile_markdown();
                let spoken = state.compile_spoken_briefing();

                ui.label(
                    egui::RichText::new("DISPATCH TO COMMUNICATOR")
                        .color(theme::dim())
                        .strong()
                        .size(11.0),
                );
                ui.add_space(4.0);

                egui::Frame::none()
                    .fill(theme::card())
                    .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                    .rounding(egui::Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Channel:").color(theme::text_secondary()).size(12.0));
                            if ui::clickable_pill(
                                ui,
                                state.dispatch_target.label(),
                                theme::accent(),
                                true,
                            )
                            .on_hover_text("Click to cycle: Mattermost (#agents) → Telegram → Both")
                            .clicked()
                            {
                                state.dispatch_target = state.dispatch_target.next();
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut state.include_written, "Written Markdown");
                            ui.checkbox(&mut state.include_voice, "Voice Briefing (MP3)");
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            let can_send = !state.dispatching && (state.include_written || state.include_voice);
                            let send_lbl = if state.dispatching {
                                "Sending Plan + Voice…"
                            } else {
                                "↗ Send Plan Now"
                            };
                            if ui
                                .add_enabled(
                                    can_send,
                                    egui::Button::new(
                                        egui::RichText::new(send_lbl)
                                            .color(theme::on_accent())
                                            .strong()
                                            .size(12.5),
                                    )
                                    .fill(theme::accent())
                                    .rounding(egui::Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                action = PlannerAction::Dispatch {
                                    target: state.dispatch_target,
                                    title: state.board.title.clone(),
                                    markdown: md.clone(),
                                    spoken_script: spoken.clone(),
                                    include_written: state.include_written,
                                    include_voice: state.include_voice,
                                };
                            }

                            if ui::ghost_button(ui, "▶ Hear Briefing")
                                .on_hover_text("Synthesize & play the voice briefing locally right now")
                                .clicked()
                            {
                                action = PlannerAction::PreviewVoice(spoken.clone());
                            }
                        });

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui::ghost_button(ui, "+ Save .md to Project")
                                .on_hover_text("Write compiled Markdown into plans/<slug>.md in workspace")
                                .clicked()
                            {
                                let out_dir = workspace_dir.join("plans");
                                let _ = std::fs::create_dir_all(&out_dir);
                                let out_file = out_dir.join(format!("{}.md", slugify(&state.board.title)));
                                match std::fs::write(&out_file, &md) {
                                    Ok(()) => {
                                        state.banner = Some((true, format!("Saved {}", out_file.display())));
                                    }
                                    Err(e) => {
                                        state.banner = Some((false, format!("Save failed: {e}")));
                                    }
                                }
                            }
                            if ui::ghost_button(ui, ">_ Paste to Term")
                                .on_hover_text("Save .md and send path into active PTY terminal")
                                .clicked()
                            {
                                let out_dir = plans_dir().join("exports");
                                let _ = std::fs::create_dir_all(&out_dir);
                                let out_file = out_dir.join(format!("{}.md", slugify(&state.board.title)));
                                let _ = std::fs::write(&out_file, &md);
                                action = PlannerAction::SendToTerminal(format!(
                                    "cat '{}'\n",
                                    out_file.display()
                                ));
                            }
                            if ui::ghost_button(ui, "Copy .md")
                                .clicked()
                            {
                                ui.ctx().copy_text(md.clone());
                                state.banner = Some((true, "Copied Markdown plan to clipboard.".to_string()));
                            }
                        });
                    });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("VOICE BRIEFING PREVIEW")
                        .color(theme::dim())
                        .strong()
                        .size(11.0),
                );
                egui::Frame::none()
                    .fill(theme::field())
                    .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(&spoken)
                                .color(theme::text_secondary())
                                .italics()
                                .size(11.8),
                        );
                    });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("COMPILED EXECUTION PLAN")
                        .color(theme::dim())
                        .strong()
                        .size(11.0),
                );
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui::drag_select_autoscroll(ui);
                        let mut view_md = md;
                        ui.add(
                            egui::TextEdit::multiline(&mut view_md)
                                .font(egui::FontId::monospace(11.5))
                                .desired_width(f32::INFINITY),
                        );
                    });
            });
    }

    // 3. Selected Edge Label Bar (bottom mini-inspector when an edge is selected)
    if let Some(eid) = state.selected_edge {
        if state.board.edges.iter().any(|e| e.id == eid) {
            egui::TopBottomPanel::bottom("planner-edge-bar")
                .frame(
                    egui::Frame::none()
                        .fill(theme::panel())
                        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                        .inner_margin(egui::Margin::symmetric(12.0, 5.0)),
                )
                .show_inside(ui, |ui| {
                    let mut delete_edge = false;
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Wire label:").color(theme::dim()).size(12.0));
                        if let Some(edge) = state.board.edges.iter_mut().find(|e| e.id == eid) {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut edge.label)
                                        .desired_width(220.0)
                                        .hint_text(egui::RichText::new("e.g. JSON payload, on success, webhook…").color(theme::dim().gamma_multiply(0.45))),
                                )
                                .changed()
                            {
                                state.dirty_save = true;
                            }
                        }
                        if ui::ghost_button(ui, "✕ Disconnect Wire").clicked() {
                            delete_edge = true;
                        }
                    });
                    if delete_edge {
                        state.push_undo();
                        state.board.edges.retain(|e| e.id != eid);
                        state.selected_edge = None;
                    }
                });
        } else {
            state.selected_edge = None;
        }
    }

    // 4. Main Interactive Drafting Canvas
    egui::CentralPanel::default()
        .frame(egui::Frame::none().inner_margin(egui::Margin::ZERO))
        .show_inside(ui, |ui| {
            render_canvas(ui, state);
        });

    if state.dirty_save
        && state.dragging_node.is_none()
        && state.resizing_node.is_none()
        && state.active_stroke.is_none()
        && state.active_shape.is_none()
    {
        state.save_current();
    }

    action
}

fn render_canvas(ui: &mut egui::Ui, state: &mut PlannerState) {
    let sc = sheet_colors(state.board.surface);
    let canvas_rect = ui.available_rect_before_wrap();
    let canvas_id = ui.id().with("plan-studio-canvas");
    let canvas_resp = ui.interact(canvas_rect, canvas_id, egui::Sense::click_and_drag());

    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, 0.0, sc.canvas);

    // Coordinate transforms: world <-> screen
    let zoom = state.board.zoom.clamp(0.25, 3.0);
    let pan = egui::vec2(state.board.pan[0], state.board.pan[1]);
    let to_screen = |w: [f32; 2]| -> egui::Pos2 {
        canvas_rect.min + pan + egui::vec2(w[0] * zoom, w[1] * zoom)
    };
    let to_world = |s: egui::Pos2| -> [f32; 2] {
        let d = s - canvas_rect.min - pan;
        [d.x / zoom, d.y / zoom]
    };

    // Smooth cursor-anchored zoom on mouse scroll wheel (works even when hovering over nodes!)
    if let Some(ptr) = ui.input(|i| i.pointer.hover_pos()) {
        if canvas_rect.contains(ptr) {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            let raw_scroll = ui.input(|i| i.raw_scroll_delta);
            let eff_scroll = if scroll.length_sq() > 0.01 { scroll } else { raw_scroll };
            let zoom_delta = ui.input(|i| i.zoom_delta());
            let shift_held = ui.input(|i| i.modifiers.shift);

            if (zoom_delta - 1.0).abs() > 0.001 {
                let before = to_world(ptr);
                state.board.zoom = (state.board.zoom * zoom_delta).clamp(0.25, 3.0);
                let new_zoom = state.board.zoom;
                let new_pan = ptr - canvas_rect.min - egui::vec2(before[0] * new_zoom, before[1] * new_zoom);
                state.board.pan = [new_pan.x, new_pan.y];
                state.dirty_save = true;
            } else if eff_scroll.y.abs() > 0.1 && !shift_held && state.editing_node.is_none() {
                let before = to_world(ptr);
                let factor = (eff_scroll.y * 0.0024).exp();
                state.board.zoom = (state.board.zoom * factor).clamp(0.25, 3.0);
                let new_zoom = state.board.zoom;
                let new_pan = ptr - canvas_rect.min - egui::vec2(before[0] * new_zoom, before[1] * new_zoom);
                state.board.pan = [new_pan.x, new_pan.y];
                state.dirty_save = true;
            } else if eff_scroll.length_sq() > 0.1 && shift_held {
                state.board.pan[0] += eff_scroll.x + eff_scroll.y;
                state.dirty_save = true;
            }
        }
    }

    let space_held = ui.input(|i| i.key_down(egui::Key::Space));
    let middle_drag = ui.input(|i| i.pointer.middle_down());
    let right_drag = ui.input(|i| i.pointer.secondary_down());

    // Start fluent canvas pan when dragging empty canvas in Move mode, or Space/Middle/Right drag
    if (middle_drag || right_drag) && ui.input(|i| i.pointer.hover_pos().is_some_and(|p| canvas_rect.contains(p))) {
        state.panning_canvas = true;
    } else if canvas_resp.drag_started()
        && state.dragging_node.is_none()
        && state.resizing_node.is_none()
        && state.wiring_from.is_none()
        && (space_held || state.tool == PlanTool::Select)
    {
        state.panning_canvas = true;
        state.editing_node = None;
    }

    if state.panning_canvas {
        if ui.input(|i| i.pointer.any_down()) {
            let delta = ui.input(|i| i.pointer.delta());
            state.board.pan[0] += delta.x;
            state.board.pan[1] += delta.y;
            state.dirty_save = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else {
            state.panning_canvas = false;
        }
    } else if canvas_resp.hovered() && (space_held || state.tool == PlanTool::Select) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    // Paint subtle architectural dot/blueprint grid
    let step = (24.0 * zoom).max(12.0);
    let ox = state.board.pan[0].rem_euclid(step);
    let oy = state.board.pan[1].rem_euclid(step);
    if state.board.surface == SheetSurface::Blueprint {
        let mut x = canvas_rect.left() + ox;
        while x < canvas_rect.right() {
            painter.line_segment(
                [egui::pos2(x, canvas_rect.top()), egui::pos2(x, canvas_rect.bottom())],
                egui::Stroke::new(1.0_f32, sc.dot),
            );
            x += step;
        }
        let mut y = canvas_rect.top() + oy;
        while y < canvas_rect.bottom() {
            painter.line_segment(
                [egui::pos2(canvas_rect.left(), y), egui::pos2(canvas_rect.right(), y)],
                egui::Stroke::new(1.0_f32, sc.dot),
            );
            y += step;
        }
    } else {
        let mut x = canvas_rect.left() + ox;
        while x < canvas_rect.right() {
            let mut y = canvas_rect.top() + oy;
            while y < canvas_rect.bottom() {
                painter.circle_filled(egui::pos2(x, y), 1.15, sc.dot);
                y += step;
            }
            x += step;
        }
    }

    // Paint Zone rectangles & sketched arrows (underneath nodes)
    for shape in &state.board.shapes {
        paint_shape(&painter, shape, zoom, &to_screen, sc.is_light_sheet);
    }
    if let Some(active_sh) = &state.active_shape {
        paint_shape(&painter, active_sh, zoom, &to_screen, sc.is_light_sheet);
    }

    // Paint Freehand Ink Strokes
    for stroke in &state.board.strokes {
        paint_stroke(&painter, stroke, zoom, &to_screen, sc.is_light_sheet);
    }
    if let Some(active_st) = &state.active_stroke {
        paint_stroke(&painter, active_st, zoom, &to_screen, sc.is_light_sheet);
    }

    // Compute port positions for every node
    let mut out_ports: BTreeMap<u64, egui::Pos2> = BTreeMap::new();
    let mut in_ports: BTreeMap<u64, egui::Pos2> = BTreeMap::new();
    for n in &state.board.nodes {
        let min = to_screen(n.pos);
        let sz = egui::vec2(n.size[0] * zoom, n.size[1] * zoom);
        let r = egui::Rect::from_min_size(min, sz);
        in_ports.insert(n.id, egui::pos2(r.left(), r.center().y));
        out_ports.insert(n.id, egui::pos2(r.right(), r.center().y));
    }

    // Paint n8n-style Cubic Bezier Edges + Traveling Signal Pulses
    let time = ui.input(|i| i.time) as f32;
    let mut clicked_edge: Option<u64> = None;
    let ptr_pos = ui.input(|i| i.pointer.interact_pos());

    for edge in &state.board.edges {
        if let (Some(&p0), Some(&p3)) = (out_ports.get(&edge.from), in_ports.get(&edge.to)) {
            let dx = ((p3.x - p0.x).abs() * 0.5).max(52.0 * zoom);
            let p1 = egui::pos2(p0.x + dx, p0.y);
            let p2 = egui::pos2(p3.x - dx, p3.y);
            let col = swatch_color(edge.color_idx, sc.is_light_sheet);
            let is_sel = state.selected_edge == Some(edge.id);

            let bezier = egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, p1, p2, p3],
                false,
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(if is_sel { 3.2 * zoom } else { 2.1 * zoom }, col),
            );
            painter.add(bezier);

            // Arrowhead at destination port
            let tip = p3 - egui::vec2(5.0 * zoom, 0.0);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    p3,
                    tip + egui::vec2(-6.0 * zoom, -4.5 * zoom),
                    tip + egui::vec2(-6.0 * zoom, 4.5 * zoom),
                ],
                col,
                egui::Stroke::NONE,
            ));

            // Animated signal pulse dot
            if state.animate_pulses {
                let t = (time * 0.55 + (edge.id as f32 * 0.23)).fract();
                let pulse_pos = cubic_bezier_pt(p0, p1, p2, p3, t);
                painter.circle_filled(pulse_pos, 3.4 * zoom, col);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(36));
            }

            // Edge midpoint pill / hit target
            let mid = cubic_bezier_pt(p0, p1, p2, p3, 0.5);
            if !edge.label.trim().is_empty() || is_sel {
                let txt = if edge.label.trim().is_empty() {
                    "wire"
                } else {
                    edge.label.trim()
                };
                let gal = painter.layout_no_wrap(
                    txt.to_string(),
                    egui::FontId::proportional((10.5 * zoom).clamp(9.0, 14.0)),
                    sc.ink_primary,
                );
                let pill = egui::Rect::from_center_size(
                    mid,
                    gal.size() + egui::vec2(10.0 * zoom, 4.0 * zoom),
                );
                painter.rect_filled(pill, 99.0, sc.card_bg);
                painter.rect_stroke(pill, 99.0, egui::Stroke::new(1.0_f32, col));
                painter.galley(pill.min + egui::vec2(5.0 * zoom, 2.0 * zoom), gal, sc.ink_primary);
            }

            if canvas_resp.clicked() {
                if let Some(click_p) = ptr_pos {
                    if near_bezier(p0, p1, p2, p3, click_p, 9.0) {
                        clicked_edge = Some(edge.id);
                    }
                }
            }
        }
    }

    if let Some(eid) = clicked_edge {
        if state.tool == PlanTool::Eraser {
            state.push_undo();
            state.board.edges.retain(|e| e.id != eid);
        } else {
            state.selected_edge = Some(eid);
            state.selected_node = None;
        }
    }

    // Render Interactive Node Cards
    let mut node_to_delete: Option<u64> = None;
    let mut finish_wire_to: Option<u64> = None;
    let mut spawn_wired_at: Option<egui::Pos2> = None;
    let node_ids: Vec<u64> = state.board.nodes.iter().map(|n| n.id).collect();

    for nid in node_ids {
        let Some(idx) = state.board.nodes.iter().position(|n| n.id == nid) else {
            continue;
        };
        let node_pos = state.board.nodes[idx].pos;
        let node_size = state.board.nodes[idx].size;
        let rect = egui::Rect::from_min_size(
            to_screen(node_pos),
            egui::vec2(node_size[0] * zoom, node_size[1] * zoom),
        );
        if !canvas_rect.intersects(rect.expand(40.0)) {
            continue;
        }

        let col = swatch_color(state.board.nodes[idx].color_idx, sc.is_light_sheet);
        let is_selected = state.selected_node == Some(nid);

        // Subtle card elevation + accent top spine
        painter.rect_filled(
            rect.translate(egui::vec2(0.0, 2.0 * zoom)),
            8.0 * zoom,
            egui::Color32::from_black_alpha(if sc.is_light_sheet { 18 } else { 48 }),
        );
        painter.rect_filled(rect, 8.0 * zoom, sc.card_bg);
        let top_bar = egui::Rect::from_min_max(
            rect.min,
            egui::pos2(rect.right(), rect.top() + 4.0 * zoom),
        );
        painter.rect_filled(
            top_bar,
            egui::Rounding {
                nw: 8.0 * zoom,
                ne: 8.0 * zoom,
                sw: 0.0,
                se: 0.0,
            },
            col,
        );
        painter.rect_stroke(
            rect,
            8.0 * zoom,
            egui::Stroke::new(
                if is_selected { 2.0_f32 } else { 1.0_f32 },
                if is_selected { col } else { sc.card_border },
            ),
        );

        // Whole-card fluent hand-grab handle (grab ANYWHERE on the card in Move mode; double-click to edit!)
        let is_editing = state.editing_node == Some(nid);
        let header_h = (26.0 * zoom).clamp(20.0, 34.0);
        let drag_rect = if is_editing {
            egui::Rect::from_min_max(
                rect.min + egui::vec2(0.0, 4.0 * zoom),
                egui::pos2(rect.right(), rect.top() + header_h + 4.0 * zoom),
            )
        } else {
            rect
        };
        let drag_id = canvas_id.with(("node-drag", nid));
        let drag_resp = ui.interact(drag_rect, drag_id, egui::Sense::click_and_drag());
        if drag_resp.hovered() && state.tool != PlanTool::Eraser {
            ui.ctx().set_cursor_icon(if state.dragging_node.is_some() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }

        if drag_resp.double_clicked() && state.tool != PlanTool::Eraser {
            state.selected_node = Some(nid);
            state.selected_edge = None;
            state.editing_node = Some(nid);
        } else if drag_resp.clicked() {
            if state.tool == PlanTool::Eraser {
                node_to_delete = Some(nid);
            } else {
                state.selected_node = Some(nid);
                state.selected_edge = None;
                if state.editing_node != Some(nid) {
                    state.editing_node = None;
                }
            }
        }
        if drag_resp.drag_started() && !space_held && state.tool != PlanTool::Eraser {
            state.push_undo();
            state.selected_node = Some(nid);
            if !is_editing {
                state.editing_node = None;
            }
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let world_p = to_world(p);
                let offset = egui::vec2(world_p[0] - node_pos[0], world_p[1] - node_pos[1]);
                state.dragging_node = Some((nid, offset));
            }
        }

        // Inside-card UI (Kind pill, Status pill, Edit toggle, Delete, Title + Body)
        let inner = rect.shrink2(egui::vec2(8.0 * zoom, 6.0 * zoom));
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child_ui.set_clip_rect(inner.intersect(canvas_rect));

        child_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let kind = state.board.nodes[idx].kind;
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new(kind.badge())
                            .color(col)
                            .strong()
                            .size((9.8 * zoom).clamp(8.5, 12.0)),
                    )
                    .fill(col.gamma_multiply(0.14))
                    .stroke(egui::Stroke::NONE)
                    .rounding(4.0),
                )
                .on_hover_text("Click to cycle node type")
                .clicked()
            {
                let next_k = kind.next();
                state.board.nodes[idx].kind = next_k;
                state.board.nodes[idx].color_idx = next_k.default_color_idx();
                state.dirty_save = true;
            }

            let st = state.board.nodes[idx].status;
            let st_col = match st {
                NodeStatus::Todo => sc.ink_muted,
                NodeStatus::NextUp => swatch_color(2, sc.is_light_sheet),
                NodeStatus::Ready => swatch_color(0, sc.is_light_sheet),
            };
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new(st.glyph())
                            .color(st_col)
                            .size((9.8 * zoom).clamp(8.5, 12.0)),
                    )
                    .frame(false),
                )
                .on_hover_text("Click to cycle status: Todo → Focus → Ready")
                .clicked()
            {
                state.board.nodes[idx].status = st.next();
                state.dirty_save = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("✕")
                                .color(sc.ink_muted)
                                .size((10.0 * zoom).clamp(8.5, 12.0)),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Delete node")
                    .clicked()
                {
                    node_to_delete = Some(nid);
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(if is_editing { "Done" } else { "Edit" })
                                .color(if is_editing { col } else { sc.ink_muted })
                                .size((9.6 * zoom).clamp(8.5, 11.5)),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Edit node text (or double-click card)")
                    .clicked()
                {
                    state.editing_node = if is_editing { None } else { Some(nid) };
                    state.selected_node = Some(nid);
                }
            });
        });

        // Title + Body: crisp non-blocking text in Grab mode, inline TextEdit when double-clicked/Edit
        if zoom >= 0.42 {
            if is_editing {
                let t_resp = child_ui.add(
                    egui::TextEdit::singleline(&mut state.board.nodes[idx].title)
                        .frame(false)
                        .text_color(sc.ink_primary)
                        .font(egui::FontId::proportional((13.0 * zoom).clamp(10.0, 16.0)))
                        .hint_text(egui::RichText::new("Step title…").color(theme::dim().gamma_multiply(0.45))),
                );
                if t_resp.changed() {
                    state.dirty_save = true;
                }
                if t_resp.gained_focus() {
                    state.selected_node = Some(nid);
                }

                let b_resp = child_ui.add(
                    egui::TextEdit::multiline(&mut state.board.nodes[idx].body)
                        .frame(false)
                        .text_color(sc.ink_secondary)
                        .font(egui::FontId::proportional((11.2 * zoom).clamp(9.0, 14.0)))
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(egui::RichText::new("Details, files, or notes…").color(theme::dim().gamma_multiply(0.45))),
                );
                if b_resp.changed() {
                    state.dirty_save = true;
                }
                if b_resp.gained_focus() {
                    state.selected_node = Some(nid);
                }
            } else {
                let title_str = if state.board.nodes[idx].title.trim().is_empty() {
                    "Untitled Step"
                } else {
                    state.board.nodes[idx].title.as_str()
                };
                child_ui.add_space(2.0 * zoom);
                child_ui.add(
                    egui::Label::new(
                        egui::RichText::new(title_str)
                            .strong()
                            .color(sc.ink_primary)
                            .size((13.0 * zoom).clamp(9.5, 16.5)),
                    )
                    .selectable(false)
                    .wrap(),
                );
                if !state.board.nodes[idx].body.trim().is_empty() {
                    child_ui.add_space(2.0 * zoom);
                    child_ui.add(
                        egui::Label::new(
                            egui::RichText::new(&state.board.nodes[idx].body)
                                .color(sc.ink_secondary)
                                .size((11.2 * zoom).clamp(8.5, 14.0)),
                        )
                        .selectable(false)
                        .wrap(),
                    );
                }
            }
        }

        // Resize corner grip (bottom-right)
        let grip_rect = egui::Rect::from_center_size(
            rect.right_bottom() - egui::vec2(5.0, 5.0),
            egui::vec2(14.0, 14.0),
        );
        let grip_resp = ui
            .interact(grip_rect, canvas_id.with(("node-resize", nid)), egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        painter.line_segment(
            [
                rect.right_bottom() - egui::vec2(9.0, 3.0),
                rect.right_bottom() - egui::vec2(3.0, 9.0),
            ],
            egui::Stroke::new(1.2_f32, sc.ink_muted),
        );
        if grip_resp.drag_started() {
            state.push_undo();
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                state.resizing_node = Some((nid, p.to_vec2(), node_size));
            }
        }

        // Left Input Port & Right Output Port (n8n magnetic connectors!)
        let in_center = egui::pos2(rect.left(), rect.center().y);
        let out_center = egui::pos2(rect.right(), rect.center().y);
        let port_r = (6.0 * zoom).clamp(4.5, 8.0);

        let in_hit = egui::Rect::from_center_size(in_center, egui::vec2(20.0, 20.0));
        let out_hit = egui::Rect::from_center_size(out_center, egui::vec2(20.0, 20.0));
        let in_resp = ui.interact(in_hit, canvas_id.with(("port-in", nid)), egui::Sense::hover());
        let out_resp = ui
            .interact(out_hit, canvas_id.with(("port-out", nid)), egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Crosshair)
            .on_hover_text("Drag to connect to another node (or drop on blank space to create + connect)");

        painter.circle_filled(in_center, port_r, sc.card_bg);
        painter.circle_stroke(
            in_center,
            port_r,
            egui::Stroke::new(if in_resp.hovered() { 2.4_f32 } else { 1.6_f32 }, col),
        );
        painter.circle_filled(
            out_center,
            if out_resp.hovered() { port_r + 1.4 } else { port_r },
            col,
        );

        if out_resp.drag_started() {
            state.wiring_from = Some(nid);
        }
        if state.wiring_from.is_some() && state.wiring_from != Some(nid) {
            if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                if rect.expand(12.0).contains(p) && ui.input(|i| i.pointer.any_released()) {
                    finish_wire_to = Some(nid);
                }
            }
        }
    }

    if let Some(del_id) = node_to_delete {
        state.push_undo();
        state.board.nodes.retain(|n| n.id != del_id);
        state.board.edges.retain(|e| e.from != del_id && e.to != del_id);
        if state.selected_node == Some(del_id) {
            state.selected_node = None;
        }
    }

    // Live Dragging of Nodes & Resizing (silky 1px glide; Shift snaps to 16px grid)
    if let Some((nid, offset)) = state.dragging_node {
        if ui.input(|i| i.pointer.primary_down()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let w = to_world(p);
                let mut nx = w[0] - offset.x;
                let mut ny = w[1] - offset.y;
                if ui.input(|i| i.modifiers.shift) {
                    nx = (nx / 16.0).round() * 16.0;
                    ny = (ny / 16.0).round() * 16.0;
                }
                if let Some(n) = state.board.nodes.iter_mut().find(|n| n.id == nid) {
                    n.pos = [nx, ny];
                    state.dirty_save = true;
                }
            }
        } else {
            state.dragging_node = None;
        }
    }

    if let Some((nid, start_px, orig_sz)) = state.resizing_node {
        if ui.input(|i| i.pointer.primary_down()) {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let d = (p.to_vec2() - start_px) / zoom;
                if let Some(n) = state.board.nodes.iter_mut().find(|n| n.id == nid) {
                    n.size = [(orig_sz[0] + d.x).max(165.0), (orig_sz[1] + d.y).max(86.0)];
                    state.dirty_save = true;
                }
            }
        } else {
            state.resizing_node = None;
        }
    }

    // Live Wire Dragging Preview + Drop-to-Connect or Drop-to-Spawn!
    if let Some(src_id) = state.wiring_from {
        if let Some(&p0) = out_ports.get(&src_id) {
            if let Some(cur_p) = ui.input(|i| i.pointer.interact_pos()) {
                let dx = ((cur_p.x - p0.x).abs() * 0.5).max(40.0);
                let bez = egui::epaint::CubicBezierShape::from_points_stroke(
                    [p0, egui::pos2(p0.x + dx, p0.y), egui::pos2(cur_p.x - dx, cur_p.y), cur_p],
                    false,
                    egui::Color32::TRANSPARENT,
                    egui::Stroke::new(2.2_f32, swatch_color(state.active_color, sc.is_light_sheet)),
                );
                painter.add(bez);
                if ui.input(|i| i.pointer.any_released()) && finish_wire_to.is_none() {
                    spawn_wired_at = Some(cur_p);
                }
            }
        }
        if ui.input(|i| i.pointer.any_released()) {
            if let Some(dst_id) = finish_wire_to {
                state.push_undo();
                state.connect_nodes(src_id, dst_id, "");
            } else if let Some(drop_pos) = spawn_wired_at {
                // n8n delight: dropping a wire onto open paper spawns a connected next step!
                state.push_undo();
                let w = to_world(drop_pos);
                let new_id = state.add_node_raw(
                    NodeKind::Step,
                    "Next Step",
                    "",
                    [w[0], w[1] - 48.0],
                );
                state.connect_nodes(src_id, new_id, "");
                state.selected_node = Some(new_id);
            }
            state.wiring_from = None;
        }
    }

    // Canvas-level tools (AddNode, Pen, Zone, Arrow, Eraser on strokes/shapes, Double-click quick node)
    if !space_held && !middle_drag && state.wiring_from.is_none() && state.dragging_node.is_none() {
        match state.tool {
            PlanTool::Select => {
                if canvas_resp.double_clicked() {
                    if let Some(p) = ptr_pos {
                        state.push_undo();
                        let w = to_world(p);
                        let nid = state.add_node_raw(
                            NodeKind::Step,
                            "New Step",
                            "",
                            [w[0] - 95.0, w[1] - 45.0],
                        );
                        state.selected_node = Some(nid);
                    }
                } else if canvas_resp.clicked() && clicked_edge.is_none() {
                    state.selected_node = None;
                    state.selected_edge = None;
                    state.editing_node = None;
                }
            }
            PlanTool::AddNode => {
                if canvas_resp.clicked() {
                    if let Some(p) = ptr_pos {
                        state.push_undo();
                        let w = to_world(p);
                        let kind = if state.board.nodes.is_empty() {
                            NodeKind::Goal
                        } else {
                            NodeKind::Step
                        };
                        let nid = state.add_node_raw(
                            kind,
                            if kind == NodeKind::Goal { "Primary Goal" } else { "Step" },
                            "",
                            [w[0] - 95.0, w[1] - 45.0],
                        );
                        state.selected_node = Some(nid);
                        state.tool = PlanTool::Select;
                    }
                }
            }
            PlanTool::Pen => {
                if canvas_resp.drag_started() {
                    if let Some(p) = ptr_pos {
                        state.push_undo();
                        state.active_stroke = Some(SketchStroke {
                            points: vec![to_world(p)],
                            color_idx: state.active_color,
                            width: state.stroke_width,
                        });
                    }
                } else if canvas_resp.dragged() {
                    if let (Some(st), Some(p)) = (&mut state.active_stroke, ptr_pos) {
                        let w = to_world(p);
                        let add = st
                            .points
                            .last()
                            .map(|last| (last[0] - w[0]).hypot(last[1] - w[1]) >= 2.0)
                            .unwrap_or(true);
                        if add {
                            st.points.push(w);
                        }
                    }
                } else if canvas_resp.drag_stopped() {
                    if let Some(st) = state.active_stroke.take() {
                        if st.points.len() >= 2 {
                            state.board.strokes.push(st);
                            state.dirty_save = true;
                        }
                    }
                }
            }
            PlanTool::Zone | PlanTool::Arrow => {
                let sk = if state.tool == PlanTool::Zone {
                    ShapeKind::ZoneRect
                } else {
                    ShapeKind::Arrow
                };
                if canvas_resp.drag_started() {
                    if let Some(p) = ptr_pos {
                        state.push_undo();
                        let w = to_world(p);
                        let id = state.board.alloc_id();
                        state.active_shape = Some(SketchShape {
                            id,
                            kind: sk,
                            start: w,
                            end: w,
                            label: if sk == ShapeKind::ZoneRect {
                                "System Zone".to_string()
                            } else {
                                String::new()
                            },
                            color_idx: state.active_color,
                        });
                    }
                } else if canvas_resp.dragged() {
                    if let (Some(sh), Some(p)) = (&mut state.active_shape, ptr_pos) {
                        sh.end = to_world(p);
                    }
                } else if canvas_resp.drag_stopped() {
                    if let Some(sh) = state.active_shape.take() {
                        let dist = (sh.end[0] - sh.start[0]).hypot(sh.end[1] - sh.start[1]);
                        if dist > 12.0 {
                            state.board.shapes.push(sh);
                            state.dirty_save = true;
                        }
                    }
                }
            }
            PlanTool::Eraser => {
                if (canvas_resp.clicked() || canvas_resp.dragged()) && ptr_pos.is_some() {
                    let w = to_world(ptr_pos.unwrap());
                    let before_s = state.board.strokes.len();
                    let before_sh = state.board.shapes.len();
                    state.board.strokes.retain(|st| {
                        !st.points
                            .iter()
                            .any(|pt| (pt[0] - w[0]).hypot(pt[1] - w[1]) < 14.0)
                    });
                    state.board.shapes.retain(|sh| {
                        let min_x = sh.start[0].min(sh.end[0]) - 8.0;
                        let max_x = sh.start[0].max(sh.end[0]) + 8.0;
                        let min_y = sh.start[1].min(sh.end[1]) - 8.0;
                        let max_y = sh.start[1].max(sh.end[1]) + 8.0;
                        !(w[0] >= min_x && w[0] <= max_x && w[1] >= min_y && w[1] <= max_y
                            && ((w[0] - sh.start[0]).abs() < 12.0
                                || (w[0] - sh.end[0]).abs() < 12.0
                                || (w[1] - sh.start[1]).abs() < 12.0
                                || (w[1] - sh.end[1]).abs() < 12.0))
                    });
                    if state.board.strokes.len() != before_s || state.board.shapes.len() != before_sh {
                        state.dirty_save = true;
                    }
                }
            }
        }
    }

    // 5. Inspiring Empty-Sheet Launchpad Overlay (only while sheet is empty)
    if state.board.is_empty() && state.active_stroke.is_none() && state.active_shape.is_none() {
        let box_w = 500.0_f32.min(canvas_rect.width() - 32.0);
        let card_rect = egui::Rect::from_center_size(
            canvas_rect.center(),
            egui::vec2(box_w, 168.0),
        );
        painter.rect_filled(card_rect, 12.0, sc.card_bg);
        painter.rect_stroke(card_rect, 12.0, egui::Stroke::new(1.0_f32, sc.card_border));

        let mut launch_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card_rect.shrink(18.0))
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        launch_ui.label(
            egui::RichText::new("Fresh Drafting Sheet")
                .color(sc.ink_primary)
                .strong()
                .size(17.0),
        );
        launch_ui.add_space(4.0);
        launch_ui.label(
            egui::RichText::new(
                "Double-click anywhere to drop a node, pick Ink (P) to sketch freely, or start from a blueprint:",
            )
            .color(sc.ink_secondary)
            .size(12.0),
        );
        launch_ui.add_space(14.0);
        launch_ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui::clickable_pill(ui, "⚡ Agent Swarm Pipeline", swatch_color(0, sc.is_light_sheet), false)
                .clicked()
            {
                state.load_template("agent_pipeline");
            }
            if ui::clickable_pill(ui, "◆ Feature Architecture", swatch_color(1, sc.is_light_sheet), false)
                .clicked()
            {
                state.load_template("feature_spec");
            }
            if ui::clickable_pill(ui, "! Root-Cause Hunt", swatch_color(2, sc.is_light_sheet), false)
                .clicked()
            {
                state.load_template("bug_hunt");
            }
        });
        launch_ui.add_space(10.0);
        launch_ui.label(
            egui::RichText::new("Drag from any right ● port into open space to spawn & wire the next step automatically.")
                .color(sc.ink_muted)
                .size(11.0),
        );
    }

    // Bottom-left subtle HUD hint
    let hud_text = format!(
        "{} nodes · {} wires · {} strokes  |  Zoom {:.0}%  |  Scroll: Zoom · Drag anywhere: Grab/Pan · Double-click node: Edit",
        state.board.nodes.len(),
        state.board.edges.len(),
        state.board.strokes.len(),
        zoom * 100.0
    );
    painter.text(
        canvas_rect.left_bottom() + egui::vec2(12.0, -10.0),
        egui::Align2::LEFT_BOTTOM,
        hud_text,
        egui::FontId::proportional(11.0),
        sc.ink_muted,
    );
}

fn paint_stroke(
    painter: &egui::Painter,
    stroke: &SketchStroke,
    zoom: f32,
    to_screen: &impl Fn([f32; 2]) -> egui::Pos2,
    light_sheet: bool,
) {
    if stroke.points.len() < 2 {
        return;
    }
    let pts: Vec<egui::Pos2> = stroke.points.iter().copied().map(to_screen).collect();
    let col = swatch_color(stroke.color_idx, light_sheet);
    painter.add(egui::Shape::line(
        pts,
        egui::Stroke::new((stroke.width * zoom).max(1.2), col),
    ));
}

fn paint_shape(
    painter: &egui::Painter,
    shape: &SketchShape,
    zoom: f32,
    to_screen: &impl Fn([f32; 2]) -> egui::Pos2,
    light_sheet: bool,
) {
    let p0 = to_screen(shape.start);
    let p1 = to_screen(shape.end);
    let col = swatch_color(shape.color_idx, light_sheet);
    match shape.kind {
        ShapeKind::ZoneRect => {
            let r = egui::Rect::from_two_pos(p0, p1);
            painter.rect_filled(r, 10.0 * zoom, col.gamma_multiply(0.07));
            painter.rect_stroke(r, 10.0 * zoom, egui::Stroke::new(1.5_f32, col.gamma_multiply(0.55)));
            if !shape.label.trim().is_empty() {
                painter.text(
                    r.left_top() + egui::vec2(10.0 * zoom, 8.0 * zoom),
                    egui::Align2::LEFT_TOP,
                    shape.label.trim(),
                    egui::FontId::proportional((11.5 * zoom).clamp(9.5, 15.0)),
                    col,
                );
            }
        }
        ShapeKind::Arrow => {
            painter.line_segment([p0, p1], egui::Stroke::new(2.2_f32 * zoom, col));
            let dir = (p1 - p0).normalized();
            if dir.length_sq() > 0.1 {
                let perp = egui::vec2(-dir.y, dir.x);
                let sz = 8.5 * zoom;
                painter.add(egui::Shape::convex_polygon(
                    vec![p1, p1 - dir * sz + perp * (sz * 0.55), p1 - dir * sz - perp * (sz * 0.55)],
                    col,
                    egui::Stroke::NONE,
                ));
            }
        }
    }
}

fn cubic_bezier_pt(p0: egui::Pos2, p1: egui::Pos2, p2: egui::Pos2, p3: egui::Pos2, t: f32) -> egui::Pos2 {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    egui::pos2(
        uuu * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + ttt * p3.y,
    )
}

fn near_bezier(
    p0: egui::Pos2,
    p1: egui::Pos2,
    p2: egui::Pos2,
    p3: egui::Pos2,
    target: egui::Pos2,
    tol: f32,
) -> bool {
    let tol2 = tol * tol;
    for step in 1..20 {
        let pt = cubic_bezier_pt(p0, p1, p2, p3, step as f32 / 20.0);
        if pt.distance_sq(target) <= tol2 {
            return true;
        }
    }
    false
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Async Communicator Dispatch (Mattermost + Telegram + ElevenLabs Voice Note)
// ─────────────────────────────────────────────────────────────────────────────

pub async fn dispatch_plan_async(
    http: reqwest::Client,
    target: DispatchTarget,
    title: String,
    markdown: String,
    spoken_script: String,
    include_written: bool,
    include_voice: bool,
) -> DispatchReport {
    let mut outcomes = Vec::new();
    let mut any_err = false;

    // 1. Synthesize voice briefing if requested
    let voice_clip = if include_voice {
        match harness_core::voice::synthesize(&http, &spoken_script, "").await {
            Ok(clip) => {
                // Also save a local copy under ~/.aura/harness-plans/exports/
                let exp_dir = plans_dir().join("exports");
                let _ = std::fs::create_dir_all(&exp_dir);
                let mp3_path = exp_dir.join(format!("{}.{}", slugify(&title), clip.extension));
                let _ = std::fs::write(&mp3_path, &clip.bytes);
                Some(clip)
            }
            Err(e) => {
                any_err = true;
                outcomes.push(format!("Voice TTS error: {e}"));
                None
            }
        }
    } else {
        None
    };

    // Always archive the written Markdown plan locally too
    let exp_dir = plans_dir().join("exports");
    let _ = std::fs::create_dir_all(&exp_dir);
    let _ = std::fs::write(exp_dir.join(format!("{}.md", slugify(&title))), &markdown);

    let send_mm = matches!(target, DispatchTarget::Mattermost | DispatchTarget::Both);
    let send_tg = matches!(target, DispatchTarget::Telegram | DispatchTarget::Both);

    if send_mm {
        match send_to_mattermost(
            &http,
            &title,
            if include_written { Some(markdown.as_str()) } else { None },
            voice_clip.as_ref(),
        )
        .await
        {
            Ok(msg) => outcomes.push(msg),
            Err(e) => {
                any_err = true;
                outcomes.push(format!("Mattermost: {e}"));
            }
        }
    }

    if send_tg {
        match send_to_telegram(
            &http,
            &title,
            if include_written { Some(markdown.as_str()) } else { None },
            voice_clip.as_ref(),
        )
        .await
        {
            Ok(msg) => outcomes.push(msg),
            Err(e) => {
                any_err = true;
                outcomes.push(format!("Telegram: {e}"));
            }
        }
    }

    DispatchReport {
        ok: !any_err,
        message: outcomes.join("  ·  "),
    }
}

async fn send_to_mattermost(
    http: &reqwest::Client,
    title: &str,
    markdown: Option<&str>,
    clip: Option<&harness_core::voice::AudioClip>,
) -> Result<String, String> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let cfg_path = PathBuf::from(home).join(".aura").join("mattermost.json");
    let raw = std::fs::read_to_string(&cfg_path)
        .map_err(|_| "Missing ~/.aura/mattermost.json".to_string())?;
    let cfg: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid mattermost.json: {e}"))?;

    let base_url = cfg
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("http://127.0.0.1:8065")
        .trim_end_matches('/');
    let token = cfg
        .pointer("/bots/aura/token")
        .or_else(|| cfg.pointer("/bots/agy/token"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "No bot token in mattermost.json".to_string())?;
    let channel_id = cfg
        .pointer("/channels/agents")
        .or_else(|| cfg.pointer("/channels/town-square"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "No target channel_id in mattermost.json".to_string())?;

    let mut file_ids: Vec<String> = Vec::new();
    if let Some(c) = clip {
        let fname = format!("{}-briefing.{}", slugify(title), c.extension);
        let part = reqwest::multipart::Part::bytes(c.bytes.clone())
            .file_name(fname)
            .mime_str("audio/mpeg")
            .map_err(|e| e.to_string())?;
        let form = reqwest::multipart::Form::new()
            .text("channel_id", channel_id.to_string())
            .part("files", part);

        let resp = http
            .post(format!("{base_url}/api/v4/files"))
            .bearer_auth(token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("upload failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("file upload HTTP {}", resp.status()));
        }
        let body: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        if let Some(arr) = body.get("file_infos").and_then(|v| v.as_array()) {
            for info in arr {
                if let Some(fid) = info.get("id").and_then(|v| v.as_str()) {
                    file_ids.push(fid.to_string());
                }
            }
        }
    }

    let msg_body = match markdown {
        Some(md) => md.to_string(),
        None => format!("🎙 **Voice Plan Briefing:** *{title}*"),
    };
    let payload = serde_json::json!({
        "channel_id": channel_id,
        "message": msg_body,
        "file_ids": file_ids,
    });
    let resp = http
        .post(format!("{base_url}/api/v4/posts"))
        .bearer_auth(token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("post failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("post HTTP {}", resp.status()));
    }

    Ok(format!(
        "Sent to Mattermost #agents{}",
        if clip.is_some() { " (+ voice briefing)" } else { "" }
    ))
}

async fn send_to_telegram(
    http: &reqwest::Client,
    title: &str,
    markdown: Option<&str>,
    clip: Option<&harness_core::voice::AudioClip>,
) -> Result<String, String> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let cfg_path = PathBuf::from(home).join(".aura").join("telegram.json");
    let raw = std::fs::read_to_string(&cfg_path)
        .map_err(|_| "Missing ~/.aura/telegram.json".to_string())?;
    let cfg: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid telegram.json: {e}"))?;

    let token = cfg
        .get("bot_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing bot_token in telegram.json".to_string())?;
    let chat_id = cfg
        .get("default_chat_id")
        .and_then(|v| {
            v.as_str()
                .map(|s| s.to_string())
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .or_else(|| {
            cfg.get("allowed_user_ids").and_then(|v| {
                v.as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str().map(|s| s.to_string()).or_else(|| x.as_i64().map(|n| n.to_string())))
            })
        })
        .ok_or_else(|| "Missing default_chat_id in telegram.json".to_string())?;

    let api = format!("https://api.telegram.org/bot{token}");

    if let Some(md) = markdown {
        // Chunk safely under Telegram's 4096-char limit
        let text: String = md.chars().take(3950).collect();
        let resp = http
            .post(format!("{api}/sendMessage"))
            .json(&serde_json::json!({
                "chat_id": chat_id,
                "text": text,
            }))
            .send()
            .await
            .map_err(|e| format!("sendMessage: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("sendMessage HTTP {}", resp.status()));
        }
    }

    if let Some(c) = clip {
        let fname = format!("{}-briefing.{}", slugify(title), c.extension);
        let part = reqwest::multipart::Part::bytes(c.bytes.clone())
            .file_name(fname)
            .mime_str("audio/mpeg")
            .map_err(|e| e.to_string())?;
        let form = reqwest::multipart::Form::new()
            .text("chat_id", chat_id)
            .text("title", format!("Plan Briefing — {title}"))
            .part("audio", part);
        let resp = http
            .post(format!("{api}/sendAudio"))
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("sendAudio: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("sendAudio HTTP {}", resp.status()));
        }
    }

    Ok(format!(
        "Sent to Telegram{}",
        if clip.is_some() { " (+ voice briefing)" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiler_orders_graph_topologically_and_builds_speech() {
        let mut s = PlannerState {
            board: PlanBoard::default(),
            available_boards: Vec::new(),
            tool: PlanTool::Select,
            active_color: 0,
            stroke_width: 2.5,
            snap_to_grid: true,
            animate_pulses: false,
            show_spec_drawer: false,
            dispatch_target: DispatchTarget::Mattermost,
            include_written: true,
            include_voice: true,
            dispatching: false,
            banner: None,
            dispatch_rx: None,
            selected_node: None,
            selected_edge: None,
            editing_node: None,
            dragging_node: None,
            panning_canvas: false,
            resizing_node: None,
            wiring_from: None,
            active_stroke: None,
            active_shape: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty_save: false,
        };
        s.board.title = "Launch Plan".to_string();
        let n_ship = s.add_node_raw(NodeKind::Step, "Ship Release", "Tag & deploy", [400.0, 100.0]);
        let n_goal = s.add_node_raw(NodeKind::Goal, "Zero-Latency Voice", "Sub-500ms first audio", [50.0, 100.0]);
        let n_build = s.add_node_raw(NodeKind::Agent, "Build Engine", "AudioTrack PCM stream", [220.0, 100.0]);
        s.connect_nodes(n_goal, n_build, "spec");
        s.connect_nodes(n_build, n_ship, "verified");

        let md = s.compile_markdown();
        assert!(md.contains("# Plan: Launch Plan"));
        assert!(md.contains("Zero-Latency Voice"));
        let idx_build = md.find("Build Engine").unwrap();
        let idx_ship = md.find("Ship Release").unwrap();
        assert!(idx_build < idx_ship, "topological order should put Build before Ship");

        let spoken = s.compile_spoken_briefing();
        assert!(spoken.contains("Launch Plan"));
        assert!(spoken.contains("Zero-Latency Voice"));
    }
}
