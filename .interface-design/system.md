# Aura Harness — Interface Design System

## Direction & Feel
- **Archetype:** Precision field instrument / technical studio (Linear, Zed, Aura Circle).
- **Canonical Identity:** **Aura Circle** orbital medallion (`/mnt/agentmem/brand/aura-circle/`) paired with the **4 fixed slanted Aura spectrum stripes** (`#E4312B`, `#F8B91E`, `#2FAE4E`, `#1AA6E0` — never recolored or desaturated per theme).
- **10-World Aura Studio Palette:**
  1. **Aura Circle (Default Dark):** Obsidian `#0B0B0E` canvas · `#101015` rail/panel · `#15151C` card · `#1D1D26` elevated · `#0D0D12` inset field · `#F5EFE1` warm ivory accent · 4 orbital quadrant accents (`#2DD4A8` teal, `#F6C86E` gold, `#F24E3E` coral, `#9B5CF6` violet).
  2. **Aura Nature (Classic Dark):** Forest `#0F130F` · Sage `#A8CC9B` · Mint `#4DCEA6`.
  3. **Atelier Paper (Classic Light):** Cotton Vellum `#F4EFDD` · Ink `#1D1C14` · Deep Teal `#147A6E`.
  4. **7 Original Material Worlds:** `Copper Basalt`, `Kyoto Vermilion`, `Saffron Indigo`, `Porcelain Cobalt` (light), `Espresso Rose`, `Arctic Lime`, `Plum Amber`.
  - Plus **9 preserved Legacy themes** (`Midnight`, `ChatGPT`, `Ember`, `Ocean`, `Dracula`, `Retro`, `Paper`, `Solarized`, `Graphite`) kept under a collapsible Classic/Legacy group for backward-compatible `config.toml` configs.
- **Reading Measure:** Chat transcript, unified composer capsule, and settings sheets center within an `820–860px` column on wide viewports so prose, diffs, and tool traces stay comfortable to scan.

## Studio Shell Geometry (7-Panel Order)
1. **Left Activity Rail (`ui/rail.rs`):** `48px` fixed width, full height. Hosts the 34px **Aura Circle** medallion at top (with 30fps 12-dot 4-quadrant orbital pulse when working, 0 repaints when idle), primary navigation icons (`Chats`, `Code`, `Plan`, `Agents`, `Plugins`), hairline divider, Studio navigation icons (`Memory`, `Skills`, `Cron`, `Channels`, `Images`), and bottom utility stack (`Theme Quick-Swatch Popover` + `Settings`).
2. **Bottom Status Strip (`ui/statusbar.rs`):** `26px` height, spanning from right of the Activity Rail to the window right edge. Left: turn state (`Ready`/`Working`/`Approval`/`Error`), live `N parallel` / `N bg running` counter when background sessions run, clickable `Target: Local` (+ non-default permission badge) opening the Execution Targets & Permissions Studio (`ui/targets.rs`, `Ctrl+Shift+T`), and clickable MCP/tools health. Right: `Chrome`, `Agent Board` (`Ctrl+K`), `>_ Term` (`Ctrl+J`). Compacts automatically below `620px`.
3. **Collapsible Conversations Sidebar (`ui/sidebar.rs`):** `240px` default (`196..=320px`), toggled with `Ctrl+\` or rail click. Includes `+ New chat (Ctrl+N)` + `◇ Blank` (`Ctrl+Shift+N`), `All | Desktop | CLI (N)` filter tabs, inset live filter input, recency buckets (`TODAY`, `YESTERDAY`, `PREVIOUS 7 DAYS`, `EARLIER`) with running/approval/unread/blank-slate badges, and live imported CLI sessions from `~/.aura/sessions/*/*.json`.
4. **Collapsible Right Inspector (`layout.rs`):** `340px` default (`180..=620px`), toggled with `Ctrl+B`. Segmented tabs: `Files`, `Preview`, `Plugins`, `Agents`.
5. **Calm Workspace Top Bar (`ui/topbar.rs`):** `38px` height above central workspace. Left: `Chat | Split | Code | Plan` segmented control, `/workspace` chip (hides below `260px` remaining), truncated session title. Right: Profile selector (`Default ▾`), `◇ Blank` / `◇ Blank Slate` isolation toggle, conditional attention pill (only on approval/command/error), and `≡ Inspector` toggle.
6. **Unified Composer Capsule (`ui/input.rs`):** Centered `860px` max width, `12px` outer radius, `6px` attachment chips, `7px` Send/Stop primary button, accent border glow on focus.
7. **Central Workspace:** Chat (with clickable Aura Circle 2×2 launchpad when empty, plus a centered violet Blank Slate isolation strip when clean-room mode is active), Split/Code editor, Plan Studio, **Memory & Standing Rules Studio (`ui/memory.rs`)**, **Reusable Skills Studio (`ui/skills.rs`)**, **Automations & Cron Studio (`ui/cron.rs`)**, **Unified Channels Hub (`ui/channels.rs`)**, **Image Generation & Editing Studio (`ui/images.rs`)**, Settings (with 2-column Aura Studio Theme Swatch Grid), and optional bottom PTY terminal drawer.

## Typography
- **Proportional:** `Inter` → `Adwaita Sans` → `Noto Sans` (system-loaded via `theme::install_fonts`, egui symbol/emoji fallbacks underneath).
- **Monospace:** `JetBrains Mono` → `Adwaita Mono` (`12.5px`).
- **Scale:** `Small 11.5px` · `Button 12.5px` · `Monospace 12.5px` · `Body 13.5px` · `Heading 18.0px` · `Hero 24.0px`.
- **Text Hierarchy (4 levels):** `theme::text()` (primary), `theme::text_secondary()` (72% blend), `theme::dim()` (metadata), `theme::faint()` (muted labels/section headers).

## Depth & Borders
- **Strategy:** Whisper-quiet tonal surface elevation (`bg` → `panel` → `card` → `card_elevated`; recessed `field` for inputs) + low-opacity alpha hairline borders (`rgba(255,255,255, 0.08)` subtle / `0.15` strong on dark; `rgba(0,0,0, 0.09)` / `0.17` on light).
- **Concentric Radii:** `12px` composer capsule, `9px` launchpad cards, `8px` section/swatch cards, `7px` primary buttons & segmented track (`5px` inner tab), `6px` sidebar rows & chips, `10px` floating modals.
- **Iconography:** Navigation icons in the rail are painted directly as crisp 1.4px vector strokes via egui `Painter` so they never degrade to font-missing tofu boxes.

## Continuous Visual QA Loop
Before marking any UI change complete:
1. Run `cargo test --workspace` (includes theme contrast checks, sidebar recency tests, and headless egui layout passes at `1440×900` and `720×540`).
2. Run `scripts/visual-qa.sh` (launches an isolated nested headless sway `1440×900` with an isolated temp `AURA_HARNESS_HOME` — never touches live display or `~/.config/aura-harness/config.toml`).
3. Visually inspect all 11 rendered PNGs in `.artifacts/qa/`:
   - `01-aura-circle-welcome.png`
   - `02-aura-nature-welcome.png`
   - `03-atelier-paper-welcome.png`
   - `04-settings-theme-grid.png`
   - `05-memory-studio.png`
   - `06-skills-studio.png`
   - `07-blank-slate.png`
   - `08-target-switcher.png`
   - `09-cron-studio.png`
   - `10-channels-hub.png`
   - `11-image-studio.png`
4. Verify the squint test: clean hierarchy, zero overlapping pills or clipped text, legible light & dark contrast, canonical medallion & 4-stripe bar crisp.
