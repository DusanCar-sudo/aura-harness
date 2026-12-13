//! Real interactive PTY terminal backend for Aura Harness.
//!
//! Spawns the user's shell inside a real pseudo-terminal (`portable-pty`),
//! streams output continuously on a background reader thread into a `vt100`
//! terminal emulator with scrollback, handles DSR cursor position queries,
//! encodes terminal keystrokes/bracketed paste, and kills child processes on drop.

use crate::theme;
use eframe::egui;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const DEFAULT_SCROLLBACK_LINES: usize = 2_000;
const MIN_ROWS: u16 = 4;
const MIN_COLS: u16 = 20;

/// Selected cell coordinate `(row, col)` in the currently visible grid.
pub type GridPos = (u16, u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSelection {
    pub anchor: GridPos,
    pub head: GridPos,
}

impl TerminalSelection {
    pub fn ordered(self) -> (GridPos, GridPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
}

pub struct TerminalShared {
    pub parser: vt100::Parser,
    pub exited: Option<u32>,
    pub dirty_seq: u64,
}

pub struct TerminalSession {
    pub id: usize,
    pub title: String,
    pub cwd: PathBuf,
    pub shared: Arc<Mutex<TerminalShared>>,
    pub selection: Option<TerminalSelection>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    last_size: (u16, u16),
    ctx_holder: Arc<Mutex<Option<egui::Context>>>,
}

impl TerminalSession {
    pub fn spawn(
        id: usize,
        cwd: PathBuf,
        rows: u16,
        cols: u16,
        ctx_holder: Arc<Mutex<Option<egui::Context>>>,
    ) -> Result<Self, String> {
        let rows = rows.max(MIN_ROWS);
        let cols = cols.max(MIN_COLS);
        let shell = detect_default_shell();
        let shell_name = Path::new(&shell)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sh")
            .to_string();
        let title = if id <= 1 {
            shell_name
        } else {
            format!("{shell_name} · {id}")
        };

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("openpty failed: {e}"))?;

        let mut cmd = CommandBuilder::new(&shell);
        if cwd.is_dir() {
            cmd.cwd(&cwd);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        if std::env::var_os("LANG").is_none() {
            cmd.env("LANG", "en_US.UTF-8");
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("spawn shell {shell} failed: {e}"))?;
        // Drop slave end in parent so EOF propagates cleanly when child exits.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("pty reader failed: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("pty writer failed: {e}"))?;

        let nz = |v: u16| std::num::NonZeroU16::new(v.max(1)).expect("non-zero u16");
        let shared = Arc::new(Mutex::new(TerminalShared {
            parser: vt100::Parser::new(nz(rows), nz(cols), DEFAULT_SCROLLBACK_LINES),
            exited: None,
            dirty_seq: 1,
        }));
        let writer_arc = Arc::new(Mutex::new(writer));
        let master_arc = Arc::new(Mutex::new(pair.master));
        let child_arc = Arc::new(Mutex::new(child));

        spawn_reader_thread(
            &mut reader,
            Arc::clone(&shared),
            Arc::clone(&writer_arc),
            Arc::clone(&child_arc),
            Arc::clone(&ctx_holder),
        );
        // Move reader into helper cleanly; note spawn_reader_thread takes ownership below.
        drop(reader);

        Ok(Self {
            id,
            title,
            cwd,
            shared,
            selection: None,
            master: master_arc,
            writer: writer_arc,
            child: child_arc,
            last_size: (rows, cols),
            ctx_holder,
        })
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    pub fn send_paste(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let bracketed = self
            .shared
            .lock()
            .map(|s| s.parser.screen().bracketed_paste())
            .unwrap_or(false);
        // Normalize CR/LF so pasted multiline text works naturally in shells.
        let normalized = text.replace("\r\n", "\n");
        if bracketed {
            let mut buf = Vec::with_capacity(normalized.len() + 12);
            buf.extend_from_slice(b"\x1b[200~");
            buf.extend_from_slice(normalized.as_bytes());
            buf.extend_from_slice(b"\x1b[201~");
            self.write_bytes(&buf);
        } else {
            self.write_bytes(normalized.as_bytes());
        }
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(MIN_ROWS);
        let cols = cols.max(MIN_COLS);
        if (rows, cols) == self.last_size {
            return;
        }
        self.last_size = (rows, cols);
        if let Ok(mut s) = self.shared.lock() {
            let nz_r = std::num::NonZeroU16::new(rows).expect("rows >= MIN_ROWS");
            let nz_c = std::num::NonZeroU16::new(cols).expect("cols >= MIN_COLS");
            s.parser.screen_mut().set_size(nz_r, nz_c);
            s.dirty_seq = s.dirty_seq.wrapping_add(1);
        }
        if let Ok(m) = self.master.lock() {
            let _ = m.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    pub fn scroll_by(&mut self, delta_lines: isize) {
        if delta_lines == 0 {
            return;
        }
        if let Ok(mut s) = self.shared.lock() {
            let current = s.parser.screen().scrollback() as isize;
            let next = (current + delta_lines).max(0) as usize;
            s.parser.screen_mut().set_scrollback(next);
            s.dirty_seq = s.dirty_seq.wrapping_add(1);
        }
        self.selection = None;
    }

    pub fn scroll_to_bottom(&mut self) {
        if let Ok(mut s) = self.shared.lock() {
            if s.parser.screen().scrollback() != 0 {
                s.parser.screen_mut().set_scrollback(0);
                s.dirty_seq = s.dirty_seq.wrapping_add(1);
            }
        }
    }

    pub fn clear(&mut self) {
        if let Ok(mut s) = self.shared.lock() {
            s.parser.screen_mut().set_scrollback(0);
            s.parser.screen_mut().clear_scrollback();
            s.dirty_seq = s.dirty_seq.wrapping_add(1);
        }
        self.selection = None;
        self.write_bytes(b"\x0c");
    }

    pub fn poll_exited(&self) -> Option<u32> {
        if let Ok(s) = self.shared.lock() {
            if let Some(code) = s.exited {
                return Some(code);
            }
        }
        if let Ok(mut ch) = self.child.lock() {
            if let Ok(Some(status)) = ch.try_wait() {
                let code = status.exit_code();
                if let Ok(mut s) = self.shared.lock() {
                    s.exited = Some(code);
                }
                return Some(code);
            }
        }
        None
    }

    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        let (a, b) = sel.ordered();
        let s = self.shared.lock().ok()?;
        let txt = extract_selection_text(s.parser.screen(), a, b);
        (!txt.is_empty()).then_some(txt)
    }

    pub fn snapshot_for_ai(&self, max_lines: usize) -> String {
        if let Some(sel) = self.selected_text() {
            return sel;
        }
        let Ok(s) = self.shared.lock() else {
            return String::new();
        };
        let screen = s.parser.screen();
        let rows = screen.size().0.get();
        let cols = screen.size().1.get();
        let mut lines: Vec<String> = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            lines.push(row_text(screen, r, 0, cols));
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        let start = lines.len().saturating_sub(max_lines.max(1));
        lines[start..].join("\n")
    }

    pub fn restart(&mut self) -> Result<(), String> {
        self.kill_child();
        let fresh = Self::spawn(
            self.id,
            self.cwd.clone(),
            self.last_size.0,
            self.last_size.1,
            Arc::clone(&self.ctx_holder),
        )?;
        *self = fresh;
        Ok(())
    }

    fn kill_child(&self) {
        if let Ok(mut ch) = self.child.lock() {
            if let Ok(None) = ch.try_wait() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.kill_child();
    }
}

fn spawn_reader_thread(
    reader_src: &mut Box<dyn Read + Send>,
    shared: Arc<Mutex<TerminalShared>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    ctx_holder: Arc<Mutex<Option<egui::Context>>>,
) {
    // Take ownership of the boxed Read out via placeholder swap cleanly.
    let mut reader: Box<dyn Read + Send> = std::mem::replace(reader_src, Box::new(std::io::empty()));
    let _ = std::thread::Builder::new()
        .name("aura-pty-reader".into())
        .spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            let mut dsr_tail = Vec::<u8>::with_capacity(8);
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => {
                        let code = child
                            .lock()
                            .ok()
                            .and_then(|mut c| c.try_wait().ok().flatten())
                            .map(|st| st.exit_code())
                            .unwrap_or(0);
                        if let Ok(mut s) = shared.lock() {
                            s.exited = Some(code);
                            s.dirty_seq = s.dirty_seq.wrapping_add(1);
                        }
                        request_repaint(&ctx_holder);
                        break;
                    }
                    Ok(n) => {
                        let chunk = &buf[..n];
                        let (ask_cursor, ask_status) = scan_dsr_queries(&mut dsr_tail, chunk);
                        let cursor_pos = {
                            if let Ok(mut s) = shared.lock() {
                                s.parser.process(chunk);
                                s.dirty_seq = s.dirty_seq.wrapping_add(1);
                                s.parser.screen().cursor_position()
                            } else {
                                (0, 0)
                            }
                        };
                        if ask_status {
                            if let Ok(mut w) = writer.lock() {
                                let _ = w.write_all(b"\x1b[0n");
                                let _ = w.flush();
                            }
                        }
                        if ask_cursor {
                            let reply = format!("\x1b[{};{}R", cursor_pos.0 + 1, cursor_pos.1 + 1);
                            if let Ok(mut w) = writer.lock() {
                                let _ = w.write_all(reply.as_bytes());
                                let _ = w.flush();
                            }
                        }
                        request_repaint(&ctx_holder);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        let code = child
                            .lock()
                            .ok()
                            .and_then(|mut c| c.try_wait().ok().flatten())
                            .map(|st| st.exit_code())
                            .unwrap_or(1);
                        if let Ok(mut s) = shared.lock() {
                            s.exited = Some(code);
                            s.dirty_seq = s.dirty_seq.wrapping_add(1);
                        }
                        request_repaint(&ctx_holder);
                        break;
                    }
                }
            }
        });
}

fn request_repaint(ctx_holder: &Arc<Mutex<Option<egui::Context>>>) {
    if let Ok(guard) = ctx_holder.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint();
        }
    }
}

/// Detects ESC[6n (cursor position report) and ESC[5n (operating status)
/// across arbitrary chunk boundaries using a 4-byte rolling tail.
fn scan_dsr_queries(tail: &mut Vec<u8>, chunk: &[u8]) -> (bool, bool) {
    let mut combined = Vec::with_capacity(tail.len() + chunk.len());
    combined.extend_from_slice(tail);
    combined.extend_from_slice(chunk);

    let ask_cursor = combined.windows(4).any(|w| w == b"\x1b[6n");
    let ask_status = combined.windows(4).any(|w| w == b"\x1b[5n");

    tail.clear();
    let keep = combined.len().min(3);
    tail.extend_from_slice(&combined[combined.len() - keep..]);
    (ask_cursor, ask_status)
}

pub struct TerminalManager {
    pub sessions: Vec<TerminalSession>,
    pub active_tab: usize,
    pub open: bool,
    pub maximized: bool,
    pub drawer_height: f32,
    pub font_size: f32,
    pub terminal_focused: bool,
    pub request_focus: bool,
    pub last_error: Option<String>,
    next_id: usize,
    ctx_holder: Arc<Mutex<Option<egui::Context>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            active_tab: 0,
            open: false,
            maximized: false,
            drawer_height: 250.0,
            font_size: 12.5,
            terminal_focused: false,
            request_focus: false,
            last_error: None,
            next_id: 1,
            ctx_holder: Arc::new(Mutex::new(None)),
        }
    }
}

impl TerminalManager {
    pub fn set_egui_ctx(&self, ctx: &egui::Context) {
        if let Ok(mut guard) = self.ctx_holder.lock() {
            if guard.is_none() {
                *guard = Some(ctx.clone());
            }
        }
    }

    pub fn ensure_tab(&mut self, cwd: &Path) {
        if self.sessions.is_empty() {
            let _ = self.new_tab(cwd);
        }
    }

    pub fn new_tab(&mut self, cwd: &Path) -> Result<usize, String> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        match TerminalSession::spawn(id, cwd.to_path_buf(), 24, 96, Arc::clone(&self.ctx_holder)) {
            Ok(session) => {
                self.sessions.push(session);
                self.active_tab = self.sessions.len() - 1;
                self.last_error = None;
                Ok(self.active_tab)
            }
            Err(e) => {
                self.last_error = Some(e.clone());
                Err(e)
            }
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.sessions.len() {
            return;
        }
        self.sessions.remove(index);
        if self.sessions.is_empty() {
            self.active_tab = 0;
            self.open = false;
            self.maximized = false;
            self.terminal_focused = false;
        } else if self.active_tab >= self.sessions.len() {
            self.active_tab = self.sessions.len() - 1;
        } else if index < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
    }

    pub fn active_session(&self) -> Option<&TerminalSession> {
        self.sessions.get(self.active_tab)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut TerminalSession> {
        self.sessions.get_mut(self.active_tab)
    }

    pub fn cd_active(&mut self, dir: &Path, fallback_cwd: &Path) {
        self.open = true;
        self.ensure_tab(fallback_cwd);
        if let Some(session) = self.active_session_mut() {
            let quoted = shell_quote_single(&dir.display().to_string());
            let cmd = format!("cd {quoted}\r");
            session.write_bytes(cmd.as_bytes());
            session.cwd = dir.to_path_buf();
        }
    }

    pub fn toggle_drawer(&mut self, cwd: &Path) {
        self.open = !self.open;
        if self.open {
            self.ensure_tab(cwd);
            self.request_focus = true;
        } else {
            self.terminal_focused = false;
            self.request_focus = false;
        }
    }
}

pub fn detect_default_shell() -> String {
    #[cfg(unix)]
    {
        if let Ok(sh) = std::env::var("SHELL") {
            let trimmed = sh.trim();
            if !trimmed.is_empty() && Path::new(trimmed).exists() {
                return trimmed.to_string();
            }
        }
        for candidate in ["/bin/bash", "/usr/bin/bash", "/bin/zsh", "/bin/sh"] {
            if Path::new(candidate).exists() {
                return candidate.to_string();
            }
        }
        "/bin/sh".to_string()
    }
    #[cfg(windows)]
    {
        "powershell.exe".to_string()
    }
}

pub fn shell_quote_single(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Maps `egui::Key` + modifiers to ANSI / VT escape bytes for special keys and
/// Ctrl combinations. Printable keys without Ctrl/Alt are handled via `Event::Text`.
pub fn encode_key_event(
    key: egui::Key,
    modifiers: egui::Modifiers,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    use egui::Key;

    let ctrl = modifiers.ctrl || modifiers.mac_cmd;
    let alt = modifiers.alt;
    let shift = modifiers.shift;

    if ctrl {
        if let Some(byte) = ctrl_byte_for_key(key, shift) {
            return if alt {
                Some(vec![0x1b, byte])
            } else {
                Some(vec![byte])
            };
        }
    }

    let mod_param = xterm_modifier_param(modifiers);
    let prefix_mod = |code: char, suffix: char| -> Vec<u8> {
        if mod_param == 1 {
            if app_cursor {
                format!("\x1bO{suffix}").into_bytes()
            } else {
                format!("\x1b[{suffix}").into_bytes()
            }
        } else {
            format!("\x1b[{code};{mod_param}{suffix}").into_bytes()
        }
    };
    let tilde_mod = |num: u8| -> Vec<u8> {
        if mod_param == 1 {
            format!("\x1b[{num}~").into_bytes()
        } else {
            format!("\x1b[{num};{mod_param}~").into_bytes()
        }
    };

    match key {
        Key::Enter => Some(if alt { b"\x1b\r".to_vec() } else { b"\r".to_vec() }),
        Key::Tab => Some(if shift {
            b"\x1b[Z".to_vec()
        } else if alt {
            b"\x1b\t".to_vec()
        } else {
            b"\t".to_vec()
        }),
        Key::Backspace => Some(if alt {
            vec![0x1b, 0x7f]
        } else {
            vec![0x7f]
        }),
        Key::Escape => Some(vec![0x1b]),
        Key::ArrowUp => Some(prefix_mod('1', 'A')),
        Key::ArrowDown => Some(prefix_mod('1', 'B')),
        Key::ArrowRight => Some(prefix_mod('1', 'C')),
        Key::ArrowLeft => Some(prefix_mod('1', 'D')),
        Key::Home => Some(prefix_mod('1', 'H')),
        Key::End => Some(prefix_mod('1', 'F')),
        Key::Insert => Some(tilde_mod(2)),
        Key::Delete => Some(tilde_mod(3)),
        Key::PageUp => Some(tilde_mod(5)),
        Key::PageDown => Some(tilde_mod(6)),
        Key::F1 => Some(fn_f1_f4('P', mod_param)),
        Key::F2 => Some(fn_f1_f4('Q', mod_param)),
        Key::F3 => Some(fn_f1_f4('R', mod_param)),
        Key::F4 => Some(fn_f1_f4('S', mod_param)),
        Key::F5 => Some(tilde_mod(15)),
        Key::F6 => Some(tilde_mod(17)),
        Key::F7 => Some(tilde_mod(18)),
        Key::F8 => Some(tilde_mod(19)),
        Key::F9 => Some(tilde_mod(20)),
        Key::F10 => Some(tilde_mod(21)),
        Key::F11 => Some(tilde_mod(23)),
        Key::F12 => Some(tilde_mod(24)),
        _ => {
            if alt && !ctrl {
                // Alt+<letter> emits ESC + ASCII lowercase/uppercase byte so Meta shortcuts
                // like Alt+B / Alt+F / Alt+D work in readline/zsh.
                if let Some(ch) = key_ascii_letter(key) {
                    let b = if shift { ch.to_ascii_uppercase() } else { ch };
                    return Some(vec![0x1b, b as u8]);
                }
            }
            None
        }
    }
}

fn fn_f1_f4(suffix: char, mod_param: u8) -> Vec<u8> {
    if mod_param == 1 {
        format!("\x1bO{suffix}").into_bytes()
    } else {
        format!("\x1b[1;{mod_param}{suffix}").into_bytes()
    }
}

fn xterm_modifier_param(m: egui::Modifiers) -> u8 {
    1 + if m.shift { 1 } else { 0 }
        + if m.alt { 2 } else { 0 }
        + if m.ctrl || m.mac_cmd { 4 } else { 0 }
}

fn key_ascii_letter(key: egui::Key) -> Option<char> {
    use egui::Key;
    Some(match key {
        Key::A => 'a',
        Key::B => 'b',
        Key::C => 'c',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::G => 'g',
        Key::H => 'h',
        Key::I => 'i',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::M => 'm',
        Key::N => 'n',
        Key::O => 'o',
        Key::P => 'p',
        Key::Q => 'q',
        Key::R => 'r',
        Key::S => 's',
        Key::T => 't',
        Key::U => 'u',
        Key::V => 'v',
        Key::W => 'w',
        Key::X => 'x',
        Key::Y => 'y',
        Key::Z => 'z',
        _ => return None,
    })
}

fn ctrl_byte_for_key(key: egui::Key, shift: bool) -> Option<u8> {
    use egui::Key;
    if let Some(ch) = key_ascii_letter(key) {
        return Some((ch as u8) - b'a' + 1);
    }
    match key {
        Key::Space | Key::Num2 if key == Key::Space || shift => Some(0x00), // Ctrl+Space / Ctrl+@
        Key::OpenBracket => Some(0x1b),                                    // Ctrl+[
        Key::Backslash => Some(0x1c),                                      // Ctrl+\
        Key::CloseBracket => Some(0x1d),                                   // Ctrl+]
        Key::Num6 if shift => Some(0x1e),                                  // Ctrl+^
        Key::Minus => Some(0x1f),                                          // Ctrl+- / Ctrl+_
        _ => None,
    }
}

/// Converts a `vt100::Color` into an Aura theme-aware `Color32`.
pub fn map_vt100_color(color: vt100::Color, is_fg: bool, is_dark: bool) -> egui::Color32 {
    match color {
        vt100::Color::Default => {
            if is_fg {
                theme::text()
            } else {
                terminal_surface_bg(is_dark)
            }
        }
        vt100::Color::Idx(idx) => xterm_256_color(idx, is_dark),
        vt100::Color::Rgb(r, g, b) => egui::Color32::from_rgb(r, g, b),
    }
}

pub fn terminal_surface_bg(is_dark: bool) -> egui::Color32 {
    if is_dark {
        theme::bg()
    } else {
        theme::field()
    }
}

fn xterm_256_color(idx: u8, is_dark: bool) -> egui::Color32 {
    // 16 ANSI colors tuned for legible contrast on dark or paper themes.
    const DARK_16: [(u8, u8, u8); 16] = [
        (30, 34, 42),    // 0 black
        (224, 108, 117), // 1 red
        (152, 195, 121), // 2 green
        (229, 192, 123), // 3 yellow
        (97, 175, 239),  // 4 blue
        (198, 120, 221), // 5 magenta
        (86, 182, 194),  // 6 cyan
        (215, 218, 224), // 7 white
        (108, 116, 132), // 8 bright black
        (244, 135, 142), // 9 bright red
        (177, 218, 145), // 10 bright green
        (243, 211, 144), // 11 bright yellow
        (127, 196, 252), // 12 bright blue
        (216, 151, 235), // 13 bright magenta
        (114, 206, 217), // 14 bright cyan
        (245, 247, 250), // 15 bright white
    ];
    const LIGHT_16: [(u8, u8, u8); 16] = [
        (36, 41, 47),    // 0 black
        (186, 38, 52),   // 1 red
        (26, 127, 55),   // 2 green
        (154, 103, 0),   // 3 yellow
        (9, 105, 218),   // 4 blue
        (130, 80, 223),  // 5 magenta
        (14, 124, 134),  // 6 cyan
        (110, 119, 129), // 7 white
        (87, 96, 106),   // 8 bright black
        (207, 34, 46),   // 9 bright red
        (45, 164, 78),   // 10 bright green
        (191, 135, 0),   // 11 bright yellow
        (33, 139, 255),  // 12 bright blue
        (164, 117, 249), // 13 bright magenta
        (27, 154, 170),  // 14 bright cyan
        (246, 248, 250), // 15 bright white
    ];
    if idx < 16 {
        let (r, g, b) = if is_dark {
            DARK_16[idx as usize]
        } else {
            LIGHT_16[idx as usize]
        };
        return egui::Color32::from_rgb(r, g, b);
    }
    if idx < 232 {
        let c = idx - 16;
        let r_i = c / 36;
        let g_i = (c % 36) / 6;
        let b_i = c % 6;
        let to_u8 = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        return egui::Color32::from_rgb(to_u8(r_i), to_u8(g_i), to_u8(b_i));
    }
    let level = 8 + (idx - 232) * 10;
    egui::Color32::from_rgb(level, level, level)
}

pub fn row_text(screen: &vt100::Screen, row: u16, col_start: u16, col_end_excl: u16) -> String {
    let mut out = String::new();
    for c in col_start..col_end_excl {
        if let Some(cell) = screen.cell(row, c) {
            if cell.is_wide_continuation() {
                continue;
            }
            let s = cell.contents();
            if s.is_empty() {
                out.push(' ');
            } else {
                out.push_str(s);
            }
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn extract_selection_text(screen: &vt100::Screen, a: GridPos, b: GridPos) -> String {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let (rows_nz, cols_nz) = screen.size();
    let max_row = rows_nz.get().saturating_sub(1);
    let max_col = cols_nz.get();
    let r0 = start.0.min(max_row);
    let r1 = end.0.min(max_row);
    let mut lines = Vec::with_capacity((r1 - r0 + 1) as usize);
    for r in r0..=r1 {
        let c0 = if r == r0 { start.1.min(max_col) } else { 0 };
        let c1 = if r == r1 {
            (end.1.saturating_add(1)).min(max_col)
        } else {
            max_col
        };
        lines.push(row_text(screen, r, c0, c1));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_handles_spaces_and_single_quotes() {
        assert_eq!(shell_quote_single("/tmp/my dir"), "'/tmp/my dir'");
        assert_eq!(shell_quote_single("it's"), "'it'\\''s'");
    }

    #[test]
    fn key_encoding_handles_ctrl_arrows_and_tabs() {
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        assert_eq!(encode_key_event(egui::Key::C, ctrl, false), Some(vec![0x03]));
        assert_eq!(encode_key_event(egui::Key::D, ctrl, false), Some(vec![0x04]));
        assert_eq!(
            encode_key_event(egui::Key::ArrowUp, egui::Modifiers::NONE, false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_key_event(egui::Key::ArrowUp, egui::Modifiers::NONE, true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode_key_event(egui::Key::ArrowRight, ctrl, false),
            Some(b"\x1b[1;5C".to_vec())
        );
        assert_eq!(
            encode_key_event(
                egui::Key::Tab,
                egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
                false
            ),
            Some(b"\x1b[Z".to_vec())
        );
    }

    #[test]
    fn dsr_scan_works_across_chunk_boundary() {
        let mut tail = Vec::new();
        assert_eq!(scan_dsr_queries(&mut tail, b"abc\x1b["), (false, false));
        assert_eq!(scan_dsr_queries(&mut tail, b"6nxyz"), (true, false));
        assert_eq!(scan_dsr_queries(&mut tail, b"\x1b[5n"), (false, true));
    }

    #[test]
    fn extract_selection_reads_reversed_and_trimmed_lines() {
        let r = std::num::NonZeroU16::new(4).unwrap();
        let c = std::num::NonZeroU16::new(20).unwrap();
        let mut parser = vt100::Parser::new(r, c, 100);
        parser.process(b"hello world  \r\nsecond line   \r\n");
        let got = extract_selection_text(parser.screen(), (1, 5), (0, 6));
        assert_eq!(got, "world\nsecond");
    }

    #[test]
    fn pty_session_spawns_and_echoes_output() {
        let holder = Arc::new(Mutex::new(None));
        let session = TerminalSession::spawn(
            1,
            std::env::temp_dir(),
            24,
            80,
            holder,
        )
        .expect("pty spawn should succeed");
        session.write_bytes(b"printf 'AURA_PTY_OK\\n'; exit\n");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut seen = false;
        while std::time::Instant::now() < deadline {
            let text = session.snapshot_for_ai(24);
            if text.contains("AURA_PTY_OK") {
                seen = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        assert!(seen, "expected PTY shell to print AURA_PTY_OK");
    }
}
