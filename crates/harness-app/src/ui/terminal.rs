//! Interactive PTY terminal drawer UI for Aura Harness.

use crate::terminal::{
    encode_key_event, extract_selection_text, map_vt100_color, terminal_surface_bg, GridPos,
    TerminalManager, TerminalSelection, TerminalSession,
};
use crate::theme;
use crate::ui;
use eframe::egui;
use std::path::Path;

pub enum TerminalAction {
    None,
    AskAi(String),
}

pub fn show(ui: &mut egui::Ui, mgr: &mut TerminalManager, project_dir: &Path) -> TerminalAction {
    mgr.set_egui_ctx(ui.ctx());
    mgr.ensure_tab(project_dir);

    let mut action = TerminalAction::None;

    // ── Header / tab strip ────────────────────────────────────────────────────
    egui::Frame::none()
        .fill(theme::panel())
        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
        .show(ui, |ui| {
            action = show_toolbar(ui, mgr, project_dir);
        });

    if let Some(err) = mgr.last_error.clone() {
        egui::Frame::none()
            .fill(theme::danger().gamma_multiply(0.14))
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(theme::danger(), format!("Terminal error: {err}"));
                    if ui::ghost_button(ui, "Retry").clicked() {
                        let _ = mgr.new_tab(project_dir);
                    }
                });
            });
    }

    // ── Active PTY canvas ─────────────────────────────────────────────────────
    let TerminalManager {
        sessions,
        active_tab,
        font_size,
        terminal_focused,
        request_focus,
        ..
    } = mgr;
    if let Some(session) = sessions.get_mut(*active_tab) {
        let exited = session.poll_exited();
        if let Some(code) = exited {
            egui::Frame::none()
                .fill(theme::panel())
                .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                .stroke(egui::Stroke::new(1.0_f32, theme::border_subtle()))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let color = if code == 0 {
                            theme::ok()
                        } else {
                            theme::warn()
                        };
                        ui.colored_label(
                            color,
                            egui::RichText::new(format!("Shell exited with code {code}")).small(),
                        );
                        if ui::clickable_pill(ui, "↻ Restart", theme::accent(), true).clicked() {
                            let _ = session.restart();
                        }
                    });
                });
        }
        if let Some(ai_payload) =
            show_terminal_canvas(ui, session, font_size, terminal_focused, request_focus, exited)
        {
            action = TerminalAction::AskAi(ai_payload);
        }
    }

    action
}

fn show_toolbar(
    ui: &mut egui::Ui,
    mgr: &mut TerminalManager,
    project_dir: &Path,
) -> TerminalAction {
    let mut action = TerminalAction::None;
    let mut close_idx: Option<usize> = None;
    let mut select_idx: Option<usize> = None;
    let mut spawn_new = false;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        ui.label(
            egui::RichText::new(">_")
                .monospace()
                .strong()
                .size(11.5)
                .color(theme::accent()),
        );

        // Tabs strip (left)
        let tab_count = mgr.sessions.len();
        for i in 0..tab_count {
            let active = i == mgr.active_tab;
            let exited = mgr.sessions[i].poll_exited();
            let title = mgr.sessions[i].title.clone();
            let fill = if active { theme::card() } else { theme::bg() };
            let stroke_col = if active {
                theme::border_strong()
            } else {
                theme::border_subtle()
            };
            let text_col = if active {
                theme::text()
            } else {
                theme::dim()
            };

            egui::Frame::none()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0_f32, stroke_col))
                .rounding(egui::Rounding::same(5.0))
                .inner_margin(egui::Margin::symmetric(7.0, 3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let dot_col = match exited {
                            None => theme::ok(),
                            Some(0) => theme::dim(),
                            Some(_) => theme::danger(),
                        };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 3.0, dot_col);

                        let label_resp = ui.add(
                            egui::Label::new(
                                egui::RichText::new(&title)
                                    .size(11.5)
                                    .color(text_col),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if label_resp.clicked() {
                            select_idx = Some(i);
                        }

                        if tab_count > 1 || exited.is_some() {
                            let x_resp = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new("×").size(12.0).color(theme::dim()),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Close terminal tab");
                            if x_resp.clicked() {
                                close_idx = Some(i);
                            }
                        }
                    });
                });
        }

        if ui
            .add(
                egui::Button::new(egui::RichText::new("+").size(12.5).color(theme::text_secondary()))
                    .frame(false)
                    .min_size(egui::vec2(20.0, 20.0)),
            )
            .on_hover_text("New shell tab in project root")
            .clicked()
        {
            spawn_new = true;
        }

        // Right-aligned actions
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            if ui::ghost_button(ui, "✕")
                .on_hover_text("Hide terminal (Ctrl+J or Ctrl+`)")
                .clicked()
            {
                mgr.open = false;
                mgr.terminal_focused = false;
            }

            let max_label = if mgr.maximized { "Restore" } else { "Expand" };
            if ui::ghost_button(ui, max_label)
                .on_hover_text(if mgr.maximized {
                    "Restore drawer height"
                } else {
                    "Maximize terminal in workspace"
                })
                .clicked()
            {
                mgr.maximized = !mgr.maximized;
            }

            if ui::ghost_button(ui, "Clear")
                .on_hover_text("Clear scrollback & redraw prompt")
                .clicked()
            {
                if let Some(s) = mgr.active_session_mut() {
                    s.clear();
                }
            }

            if ui::ghost_button(ui, "A+")
                .on_hover_text("Increase terminal font")
                .clicked()
            {
                mgr.font_size = (mgr.font_size + 1.0).min(20.0);
            }
            if ui::ghost_button(ui, "A-")
                .on_hover_text("Decrease terminal font")
                .clicked()
            {
                mgr.font_size = (mgr.font_size - 1.0).max(9.5);
            }

            if ui::ghost_button(ui, "cd Root")
                .on_hover_text(format!("cd {}", project_dir.display()))
                .clicked()
            {
                mgr.cd_active(project_dir, project_dir);
            }

            if let Some(s) = mgr.active_session() {
                if s.selected_text().is_some()
                    && ui::ghost_button(ui, "Copy")
                        .on_hover_text("Copy selection (Ctrl+Shift+C)")
                        .clicked()
                {
                    if let Some(txt) = s.selected_text() {
                        copy_to_clipboard(ui.ctx(), &txt);
                    }
                }
            }

            if ui::ghost_button(ui, "Paste")
                .on_hover_text("Paste clipboard into shell (Ctrl+Shift+V)")
                .clicked()
            {
                if let Some(txt) = read_from_clipboard() {
                    if let Some(s) = mgr.active_session_mut() {
                        s.scroll_to_bottom();
                        s.send_paste(&txt);
                    }
                }
            }

            if ui::clickable_pill(ui, "Ask AI", theme::accent(), true)
                .on_hover_text("Send selection or recent terminal output to the chat composer")
                .clicked()
            {
                if let Some(s) = mgr.active_session() {
                    let snippet = s.snapshot_for_ai(40);
                    if !snippet.trim().is_empty() {
                        action = TerminalAction::AskAi(format_terminal_for_ai(s, &snippet));
                    }
                }
            }
        });
    });

    if let Some(i) = select_idx {
        mgr.active_tab = i;
    }
    if let Some(i) = close_idx {
        mgr.close_tab(i);
    }
    if spawn_new {
        let _ = mgr.new_tab(project_dir);
    }

    action
}

fn format_terminal_for_ai(session: &TerminalSession, snippet: &str) -> String {
    format!(
        "From terminal `{}` (`{}`):\n```text\n{}\n```\n",
        session.title,
        session.cwd.display(),
        snippet.trim_end()
    )
}

fn show_terminal_canvas(
    ui: &mut egui::Ui,
    session: &mut TerminalSession,
    font_size: &mut f32,
    terminal_focused: &mut bool,
    request_focus: &mut bool,
    exited: Option<u32>,
) -> Option<String> {
    let mut ask_ai: Option<String> = None;
    let is_dark = theme::is_dark();
    let bg = terminal_surface_bg(is_dark);
    let term_id = ui.id().with(("aura-pty-canvas", session.id));

    let avail = ui.available_size();
    let canvas_size = egui::vec2(avail.x.max(120.0), avail.y.max(80.0));
    let (canvas_rect, response) = ui.allocate_exact_size(canvas_size, egui::Sense::click_and_drag());

    if *request_focus || response.clicked() || response.drag_started() || response.is_pointer_button_down_on() {
        ui.memory_mut(|m| m.request_focus(term_id));
        *request_focus = false;
    }

    let focused = ui.memory(|m| m.has_focus(term_id));
    *terminal_focused = focused;

    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                term_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    let font_id = egui::FontId::monospace(*font_size);
    let (char_w, line_h) = ui.fonts(|f| {
        let cw = f.glyph_width(&font_id, 'M').max(6.0);
        let lh = f.row_height(&font_id).max(12.0);
        (cw, lh)
    });

    let pad_x = 8.0_f32;
    let pad_y = 6.0_f32;
    let grid_origin = egui::pos2(canvas_rect.min.x + pad_x, canvas_rect.min.y + pad_y);
    let usable_w = (canvas_rect.width() - pad_x * 2.0 - 6.0).max(char_w * 20.0);
    let usable_h = (canvas_rect.height() - pad_y * 2.0).max(line_h * 4.0);
    let cols = ((usable_w / char_w).floor() as u16).max(20);
    let rows = ((usable_h / line_h).floor() as u16).max(4);

    session.resize(rows, cols);

    // ── Pointer selection + scrollback ────────────────────────────────────────
    let pos_to_cell = |pos: egui::Pos2| -> GridPos {
        let c = ((pos.x - grid_origin.x) / char_w)
            .floor()
            .clamp(0.0, cols.saturating_sub(1) as f32) as u16;
        let r = ((pos.y - grid_origin.y) / line_h)
            .floor()
            .clamp(0.0, rows.saturating_sub(1) as f32) as u16;
        (r, c)
    };

    if response.drag_started_by(egui::PointerButton::Primary) {
        if let Some(pos) = response.interact_pointer_pos() {
            let cell = pos_to_cell(pos);
            session.selection = Some(TerminalSelection {
                anchor: cell,
                head: cell,
            });
        }
    } else if response.dragged_by(egui::PointerButton::Primary) {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            let cell = pos_to_cell(pos);
            if let Some(sel) = &mut session.selection {
                sel.head = cell;
            }
            // Drag past the top/bottom edge keeps scrolling the history, like
            // every other terminal, so a long selection can be extended.
            let over = if pos.y < canvas_rect.min.y {
                canvas_rect.min.y - pos.y
            } else if pos.y > canvas_rect.max.y {
                -(pos.y - canvas_rect.max.y)
            } else {
                0.0
            };
            if over != 0.0 {
                let lines = ((over.abs() / line_h).ceil() as isize).clamp(1, 3);
                session.scroll_by(if over > 0.0 { lines } else { -lines });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
            }
        }
    } else if response.clicked_by(egui::PointerButton::Primary) {
        session.selection = None;
    } else if response.double_clicked_by(egui::PointerButton::Primary) {
        if let Some(pos) = response.interact_pointer_pos() {
            let (r, c) = pos_to_cell(pos);
            if let Ok(shared) = session.shared.lock() {
                session.selection = word_selection_at(shared.parser.screen(), r, c);
            }
        }
    }

    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() >= 1.0 {
            let lines = (scroll_y / line_h).round() as isize;
            let step = if lines == 0 {
                if scroll_y > 0.0 {
                    2
                } else {
                    -2
                }
            } else {
                lines
            };
            session.scroll_by(step);
        }
    }

    // ── Context menu ──────────────────────────────────────────────────────────
    response.context_menu(|ui| {
        let has_sel = session.selected_text().is_some();
        if ui
            .add_enabled(has_sel, egui::Button::new("Copy selection"))
            .clicked()
        {
            if let Some(txt) = session.selected_text() {
                copy_to_clipboard(ui.ctx(), &txt);
            }
            ui.close_menu();
        }
        if ui.button("Paste").clicked() {
            if let Some(txt) = read_from_clipboard() {
                session.scroll_to_bottom();
                session.send_paste(&txt);
            }
            ui.close_menu();
        }
        if ui.button("Ask AI about output").clicked() {
            let snippet = session.snapshot_for_ai(40);
            if !snippet.trim().is_empty() {
                ask_ai = Some(format_terminal_for_ai(session, &snippet));
            }
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Clear").clicked() {
            session.clear();
            ui.close_menu();
        }
    });

    // ── Keyboard routing when focused ─────────────────────────────────────────
    if focused {
        let (app_cursor, events, modifiers) = {
            let ac = session
                .shared
                .lock()
                .map(|s| s.parser.screen().application_cursor())
                .unwrap_or(false);
            let (ev, m) = ui.input(|i| (i.events.clone(), i.modifiers));
            (ac, ev, m)
        };

        for ev in events {
            match ev {
                egui::Event::Paste(txt) => {
                    if exited.is_none() {
                        session.scroll_to_bottom();
                        session.send_paste(&txt);
                    }
                }
                egui::Event::Text(txt) => {
                    // Printable non-modified text only; Ctrl/Alt/Command go via Key below.
                    if exited.is_none()
                        && !modifiers.ctrl
                        && !modifiers.mac_cmd
                        && !modifiers.alt
                        && !txt.is_empty()
                    {
                        let filtered: String = txt
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if !filtered.is_empty() {
                            session.scroll_to_bottom();
                            session.selection = None;
                            session.write_bytes(filtered.as_bytes());
                        }
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers: km,
                    ..
                } => {
                    // Drawer toggle shortcuts are handled globally in layout.rs.
                    if km.command && matches!(key, egui::Key::J | egui::Key::Backtick) {
                        continue;
                    }
                    // Copy / Paste standard terminal chords
                    if (km.ctrl || km.mac_cmd) && km.shift && key == egui::Key::C {
                        if let Some(txt) = session.selected_text() {
                            copy_to_clipboard(ui.ctx(), &txt);
                        }
                        continue;
                    }
                    if (km.ctrl || km.mac_cmd) && km.shift && key == egui::Key::V {
                        if exited.is_none() {
                            if let Some(txt) = read_from_clipboard() {
                                session.scroll_to_bottom();
                                session.send_paste(&txt);
                            }
                        }
                        continue;
                    }
                    // Shift+PageUp / PageDown scrolls scrollback locally
                    if km.shift && key == egui::Key::PageUp {
                        session.scroll_by((rows as isize / 2).max(4));
                        continue;
                    }
                    if km.shift && key == egui::Key::PageDown {
                        session.scroll_by(-((rows as isize / 2).max(4)));
                        continue;
                    }
                    // Ctrl+= / Ctrl+- font zoom inside terminal
                    if (km.ctrl || km.mac_cmd) && matches!(key, egui::Key::Plus | egui::Key::Equals)
                    {
                        *font_size = (*font_size + 1.0).min(20.0);
                        continue;
                    }
                    if (km.ctrl || km.mac_cmd) && key == egui::Key::Minus && !km.shift {
                        *font_size = (*font_size - 1.0).max(9.5);
                        continue;
                    }
                    // Ctrl+C when process already exited copies selection instead of dead write
                    if exited.is_some()
                        && (km.ctrl || km.mac_cmd)
                        && key == egui::Key::C
                    {
                        if let Some(txt) = session.selected_text() {
                            copy_to_clipboard(ui.ctx(), &txt);
                        }
                        continue;
                    }

                    if exited.is_none() {
                        if let Some(bytes) = encode_key_event(key, km, app_cursor) {
                            session.scroll_to_bottom();
                            session.selection = None;
                            session.write_bytes(&bytes);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // ── Paint terminal grid ───────────────────────────────────────────────────
    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, 0.0, bg);
    if focused {
        painter.rect_stroke(
            canvas_rect.shrink(0.5),
            0.0,
            egui::Stroke::new(1.0_f32, theme::accent().gamma_multiply(0.35)),
        );
    }

    let sel_ordered = session.selection.map(|s| s.ordered());
    let mut scrollback_offset = 0usize;

    if let Ok(shared) = session.shared.lock() {
        let screen = shared.parser.screen();
        scrollback_offset = screen.scrollback();
        let (s_rows, s_cols) = screen.size();
        let vis_rows = s_rows.get().min(rows);
        let vis_cols = s_cols.get().min(cols);

        for r in 0..vis_rows {
            let y = grid_origin.y + r as f32 * line_h;
            let mut job = egui::text::LayoutJob {
                wrap: egui::text::TextWrapping::no_max_width(),
                ..Default::default()
            };

            let mut col = 0u16;
            while col < vis_cols {
                let Some(cell) = screen.cell(r, col) else {
                    col += 1;
                    continue;
                };
                if cell.is_wide_continuation() {
                    col += 1;
                    continue;
                }

                let selected = is_cell_selected(sel_ordered, r, col);
                let (mut fg, cell_bg) = cell_colors(cell, is_dark, selected);
                if cell.dim() {
                    fg = fg.gamma_multiply(0.65);
                }

                // Coalesce run of cells sharing visual style + selection
                let start_col = col;
                let mut run_cols = if cell.is_wide() { 2u16 } else { 1u16 };
                let mut text = cell_str(cell);
                let bold = cell.bold();
                let italic = cell.italic();
                let underline = cell.underline();
                let is_default_bg = matches!(cell.bgcolor(), vt100::Color::Default)
                    && !cell.inverse()
                    && !selected;
                col = col.saturating_add(run_cols);

                while col < vis_cols {
                    let Some(next) = screen.cell(r, col) else {
                        break;
                    };
                    if next.is_wide_continuation() {
                        col += 1;
                        continue;
                    }
                    let next_sel = is_cell_selected(sel_ordered, r, col);
                    let (nfg, nbg) = cell_colors(next, is_dark, next_sel);
                    let nfg = if next.dim() {
                        nfg.gamma_multiply(0.65)
                    } else {
                        nfg
                    };
                    let n_default_bg = matches!(next.bgcolor(), vt100::Color::Default)
                        && !next.inverse()
                        && !next_sel;
                    if nfg != fg
                        || nbg != cell_bg
                        || n_default_bg != is_default_bg
                        || next.bold() != bold
                        || next.italic() != italic
                        || next.underline() != underline
                    {
                        break;
                    }
                    text.push_str(&cell_str(next));
                    let step = if next.is_wide() { 2 } else { 1 };
                    run_cols = run_cols.saturating_add(step);
                    col = col.saturating_add(step);
                }

                if !is_default_bg {
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(grid_origin.x + start_col as f32 * char_w, y),
                        egui::vec2(run_cols as f32 * char_w + 0.5, line_h + 0.5),
                    );
                    painter.rect_filled(rect, 0.0, cell_bg);
                }

                if bold {
                    // Slight brightness lift on bold ANSI text without swapping font family.
                    fg = lift_bold(fg, is_dark);
                }

                let mut fmt = egui::TextFormat::simple(font_id.clone(), fg);
                fmt.italics = italic;
                if underline {
                    fmt.underline = egui::Stroke::new(1.0_f32, fg);
                }
                job.append(&text, 0.0, fmt);
            }

            let galley = painter.layout_job(job);
            painter.galley(egui::pos2(grid_origin.x, y), galley, theme::text());
        }

        // ── Cursor overlay ────────────────────────────────────────────────────
        if scrollback_offset == 0 && !screen.hide_cursor() && exited.is_none() {
            let (crow, ccol) = screen.cursor_position();
            if crow < vis_rows && ccol < vis_cols {
                let c_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        grid_origin.x + ccol as f32 * char_w,
                        grid_origin.y + crow as f32 * line_h,
                    ),
                    egui::vec2(char_w.max(6.0), line_h),
                );
                if focused {
                    painter.rect_filled(c_rect, 1.0, theme::accent().gamma_multiply(0.36));
                    painter.rect_stroke(
                        c_rect,
                        1.0,
                        egui::Stroke::new(1.4_f32, theme::accent()),
                    );
                } else {
                    painter.rect_stroke(
                        c_rect,
                        1.0,
                        egui::Stroke::new(1.0_f32, theme::dim().gamma_multiply(0.7)),
                    );
                }
            }
        }
    }

    // ── Scrollback badge + Jump-to-live pill ──────────────────────────────────
    if scrollback_offset > 0 {
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(canvas_rect.max.x - 168.0, canvas_rect.max.y - 30.0),
            egui::vec2(158.0, 22.0),
        );
        let mut pill_ui = ui.new_child(egui::UiBuilder::new().max_rect(pill_rect));
        if ui::clickable_pill(
            &mut pill_ui,
            &format!("↑ {scrollback_offset} lines · Live ↓"),
            theme::accent(),
            true,
        )
        .clicked()
        {
            session.scroll_to_bottom();
        }
    }

    ask_ai
}

fn cell_colors(cell: &vt100::Cell, is_dark: bool, selected: bool) -> (egui::Color32, egui::Color32) {
    let mut fg = map_vt100_color(cell.fgcolor(), true, is_dark);
    let mut bg = map_vt100_color(cell.bgcolor(), false, is_dark);
    if cell.inverse() {
        std::mem::swap(&mut fg, &mut bg);
    }
    if selected {
        bg = theme::accent_soft().linear_multiply(1.35);
        fg = theme::text();
    }
    (fg, bg)
}

fn cell_str(cell: &vt100::Cell) -> String {
    let s = cell.contents();
    if s.is_empty() {
        " ".to_string()
    } else {
        s.to_string()
    }
}

fn lift_bold(color: egui::Color32, is_dark: bool) -> egui::Color32 {
    if !is_dark {
        return color;
    }
    let [r, g, b, a] = color.to_array();
    egui::Color32::from_rgba_premultiplied(
        r.saturating_add(16),
        g.saturating_add(16),
        b.saturating_add(16),
        a,
    )
}

fn is_cell_selected(sel: Option<(GridPos, GridPos)>, r: u16, c: u16) -> bool {
    let Some(((r0, c0), (r1, c1))) = sel else {
        return false;
    };
    if r < r0 || r > r1 {
        return false;
    }
    if r0 == r1 {
        return c >= c0 && c <= c1;
    }
    if r == r0 {
        c >= c0
    } else if r == r1 {
        c <= c1
    } else {
        true
    }
}

fn word_selection_at(screen: &vt100::Screen, r: u16, c: u16) -> Option<TerminalSelection> {
    let (_, cols_nz) = screen.size();
    let cols = cols_nz.get();
    let is_word = |col: u16| -> bool {
        screen
            .cell(r, col)
            .and_then(|cell| cell.contents().chars().next())
            .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':' | '~'))
    };
    if !is_word(c) {
        let single = (r, c);
        let txt = extract_selection_text(screen, single, single);
        return (!txt.trim().is_empty()).then_some(TerminalSelection {
            anchor: single,
            head: single,
        });
    }
    let mut left = c;
    while left > 0 && is_word(left - 1) {
        left -= 1;
    }
    let mut right = c;
    while right + 1 < cols && is_word(right + 1) {
        right += 1;
    }
    Some(TerminalSelection {
        anchor: (r, left),
        head: (r, right),
    })
}

pub fn copy_to_clipboard(ctx: &egui::Context, text: &str) {
    ctx.copy_text(text.to_string());
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
}

pub fn read_from_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok())
}
