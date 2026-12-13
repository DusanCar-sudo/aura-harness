//! Execution Targets & Permission Controls Studio Modal.
//!
//! Lets the user switch between `Local Host` (default full access), opt-in
//! `Local Sandbox` (bwrap/docker/podman), `Remote SSH`, and `Remote aura-serve`
//! daemons, configure permission presets (`Full Access`, `Confirm Mutating`,
//! `Read-Only`), import hosts from `~/.ssh/config`, and run live connection probes.

use crate::theme;
use crate::ui::{self, TextEditSpec};
use egui::{Align, Color32, Context, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use harness_core::targets::{
    detect_sandbox_runtimes, discover_ssh_config_hosts, ExecutionTargetKind,
    ExecutionTargetProfile, PermissionPreset, SandboxBackend, SandboxRuntimes, SshHostHint,
    TargetProbeResult,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct TargetsModalState {
    pub open: bool,
    pub selected_id: String,
    pub draft: Option<ExecutionTargetProfile>,
    pub dirty: bool,
    pub runtimes: SandboxRuntimes,
    pub ssh_hosts: Vec<SshHostHint>,
    pub probing: Option<String>,
    pub probe_results: BTreeMap<String, TargetProbeResult>,
    pub notice: Option<String>,
}

impl Default for TargetsModalState {
    fn default() -> Self {
        Self {
            open: false,
            selected_id: harness_core::targets::default_target_id(),
            draft: None,
            dirty: false,
            runtimes: SandboxRuntimes::default(),
            ssh_hosts: Vec::new(),
            probing: None,
            probe_results: BTreeMap::new(),
            notice: None,
        }
    }
}

impl TargetsModalState {
    pub fn refresh_env(&mut self) {
        self.runtimes = detect_sandbox_runtimes();
        self.ssh_hosts = discover_ssh_config_hosts();
    }

    pub fn open_for(&mut self, active_id: &str, targets: &[ExecutionTargetProfile]) {
        self.open = true;
        self.refresh_env();
        self.select(active_id, targets);
    }

    pub fn select(&mut self, id: &str, targets: &[ExecutionTargetProfile]) {
        if let Some(found) = targets.iter().find(|t| t.id == id) {
            self.selected_id = found.id.clone();
            self.draft = Some(found.clone());
            self.dirty = false;
        } else if let Some(first) = targets.first() {
            self.selected_id = first.id.clone();
            self.draft = Some(first.clone());
            self.dirty = false;
        }
    }
}

#[derive(Debug, Clone)]
pub enum TargetsAction {
    SetPermission(PermissionPreset),
    Activate(String),
    SaveDraft(ExecutionTargetProfile),
    AddTarget(ExecutionTargetProfile),
    Delete(String),
    TestConnection(ExecutionTargetProfile),
}

pub fn show_window(
    ctx: &Context,
    state: &mut TargetsModalState,
    active_target_id: &str,
    active_permission: PermissionPreset,
    targets: &[ExecutionTargetProfile],
    workspace_dir: &std::path::Path,
) -> Option<TargetsAction> {
    if !state.open {
        return None;
    }
    if state.draft.is_none() {
        state.select(active_target_id, targets);
    }

    let mut action: Option<TargetsAction> = None;
    let screen = ctx.screen_rect();
    let win_w = (screen.width() - 64.0).clamp(560.0, 820.0);
    let win_h = (screen.height() - 84.0).clamp(420.0, 580.0);

    let mut open_flag = state.open;
    egui::Window::new("Execution Targets & Permissions")
        .id(egui::Id::new("aura-targets-studio"))
        .open(&mut open_flag)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(win_w, win_h))
        .min_size(Vec2::new(560.0, 420.0))
        .max_size(Vec2::new(win_w, win_h + 120.0))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::window(&ctx.style())
                .fill(theme::panel())
                .stroke(Stroke::new(1.0_f32, theme::border_strong()))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(14.0)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(win_w - 28.0);
            // ── Top Permission Preset bar ───────────────────────────────────
            Frame::none()
                .fill(theme::card())
                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width((win_w - 54.0).max(400.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new("PERMISSIONS")
                                .color(theme::faint())
                                .strong()
                                .size(10.5),
                        );
                        for preset in PermissionPreset::ALL {
                            let selected = preset == active_permission;
                            let accent_col = match preset {
                                PermissionPreset::FullAccess => theme::ok(),
                                PermissionPreset::ConfirmMutating => theme::warn(),
                                PermissionPreset::ReadOnly => theme::quad_colors()[3],
                            };
                            let fill = if selected {
                                theme::badge_fill(accent_col)
                            } else {
                                theme::panel()
                            };
                            let stroke_col = if selected {
                                accent_col
                            } else {
                                theme::border_subtle()
                            };
                            let text_col = if selected {
                                accent_col
                            } else {
                                theme::text_secondary()
                            };
                            let btn = egui::Button::new(
                                RichText::new(preset.label()).color(text_col).size(11.5).strong(),
                            )
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, stroke_col))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(0.0, 24.0));
                            if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                action = Some(TargetsAction::SetPermission(preset));
                            }
                        }

                        ui.add_space(6.0);
                        runtime_chip(ui, "bwrap", state.runtimes.bwrap);
                        runtime_chip(ui, "docker", state.runtimes.docker);
                        runtime_chip(ui, "podman", state.runtimes.podman);
                    });

                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(active_permission.description())
                                .color(theme::dim())
                                .size(11.5),
                        )
                        .wrap(),
                    );
                });

            ui.add_space(10.0);

            // ── Split body: Left Target Roster · Right Target Inspector ─────
            let inner_w = (win_w - 28.0).max(500.0);
            let avail_h = (win_h - 128.0).max(260.0);
            let left_w = 248.0_f32.min(inner_w * 0.36);
            let right_w = (inner_w - left_w - 12.0).max(260.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                // Left column: Target roster + SSH config imports
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, avail_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let add_w = ((ui.available_width() - 5.0) * 0.5).max(80.0);
                            if ui
                                .add_sized(
                                    Vec2::new(add_w, 26.0),
                                    egui::Button::new(
                                        RichText::new("+ SSH host")
                                            .color(theme::on_accent())
                                            .size(11.5)
                                            .strong(),
                                    )
                                    .fill(theme::accent())
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                let n = targets.len() + 1;
                                let profile = ExecutionTargetProfile {
                                    id: format!("ssh-{n}"),
                                    name: format!("Remote SSH {n}"),
                                    description: "Execute tools on a remote Linux/Tailscale machine.".into(),
                                    target: ExecutionTargetKind::RemoteSsh {
                                        host: String::new(),
                                        user: whoami_user(),
                                        port: 22,
                                        remote_cwd: String::new(),
                                        identity_file: String::new(),
                                    },
                                    permission: PermissionPreset::FullAccess,
                                };
                                state.selected_id = profile.id.clone();
                                state.draft = Some(profile.clone());
                                state.dirty = false;
                                action = Some(TargetsAction::AddTarget(profile));
                            }
                            if ui
                                .add_sized(
                                    Vec2::new(add_w, 26.0),
                                    egui::Button::new(
                                        RichText::new("+ aura-serve")
                                            .color(theme::text())
                                            .size(11.5),
                                    )
                                    .fill(theme::card_elevated())
                                    .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                    .rounding(Rounding::same(6.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                let n = targets.len() + 1;
                                let profile = ExecutionTargetProfile {
                                    id: format!("serve-{n}"),
                                    name: format!("aura-serve {n}"),
                                    description: "Connect to an always-on aura-serve daemon over LAN/Tailscale.".into(),
                                    target: ExecutionTargetKind::RemoteAuraServe {
                                        url: "https://100.103.41.116:7337".into(),
                                        token_env: String::new(),
                                        token: String::new(),
                                    },
                                    permission: PermissionPreset::FullAccess,
                                };
                                state.selected_id = profile.id.clone();
                                state.draft = Some(profile.clone());
                                state.dirty = false;
                                action = Some(TargetsAction::AddTarget(profile));
                            }
                        });

                        ui.add_space(8.0);
                        ScrollArea::vertical()
                            .id_salt("targets-roster-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("SAVED TARGETS")
                                        .color(theme::faint())
                                        .strong()
                                        .size(10.0),
                                );
                                ui.add_space(4.0);
                                for prof in targets {
                                    let is_active = prof.id == active_target_id;
                                    let is_selected = prof.id == state.selected_id;
                                    if target_row(ui, prof, is_active, is_selected).clicked() {
                                        state.select(&prof.id, targets);
                                    }
                                    ui.add_space(3.0);
                                }

                                if !state.ssh_hosts.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("IMPORT FROM ~/.ssh/config")
                                            .color(theme::faint())
                                            .strong()
                                            .size(10.0),
                                    );
                                    ui.add_space(4.0);
                                    for hint in state.ssh_hosts.clone() {
                                        let host_str = hint
                                            .hostname
                                            .clone()
                                            .unwrap_or_else(|| hint.alias.clone());
                                        let already = targets.iter().any(|t| {
                                            matches!(
                                                &t.target,
                                                ExecutionTargetKind::RemoteSsh { host, .. }
                                                if host == &host_str || host == &hint.alias
                                            )
                                        });
                                        if already {
                                            continue;
                                        }
                                        let lbl = format!("+ {}", hint.alias);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl)
                                                        .color(theme::quad_colors()[0])
                                                        .size(11.5),
                                                )
                                                .fill(theme::card())
                                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                                .rounding(Rounding::same(6.0)),
                                            )
                                            .on_hover_text(format!("Import SSH host {host_str}"))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            let slug = slugify(&hint.alias);
                                            let profile = ExecutionTargetProfile {
                                                id: format!("ssh-{slug}"),
                                                name: format!("SSH · {}", hint.alias),
                                                description: format!(
                                                    "Imported from ~/.ssh/config ({host_str})."
                                                ),
                                                target: ExecutionTargetKind::RemoteSsh {
                                                    host: host_str,
                                                    user: hint.user.unwrap_or_default(),
                                                    port: hint.port,
                                                    remote_cwd: String::new(),
                                                    identity_file: hint
                                                        .identity_file
                                                        .unwrap_or_default(),
                                                },
                                                permission: PermissionPreset::FullAccess,
                                            };
                                            state.selected_id = profile.id.clone();
                                            state.draft = Some(profile.clone());
                                            state.dirty = false;
                                            action = Some(TargetsAction::AddTarget(profile));
                                        }
                                        ui.add_space(3.0);
                                    }
                                }
                            });
                    },
                );

                // Right column: Target Inspector / Editor (explicit top-down layout!)
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, avail_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        Frame::none()
                            .fill(theme::card())
                            .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(12.0))
                            .show(ui, |ui| {
                                ui.set_width((right_w - 24.0).max(220.0));
                                ui.set_min_height((avail_h - 24.0).max(220.0));
                                ScrollArea::vertical()
                                    .id_salt("targets-inspector-scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                if let Some(draft) = state.draft.as_mut() {
                                    let is_active = draft.id == active_target_id;
                                    let is_builtin = draft.id == "local-full" || draft.id == "local-sandbox";

                                    // Row 1: Title + Kind badge
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(if draft.name.trim().is_empty() {
                                                "Untitled Target"
                                            } else {
                                                draft.name.as_str()
                                            })
                                            .color(theme::text())
                                            .strong()
                                            .size(15.0),
                                        );
                                        let kind_col = target_color(&draft.target);
                                        pill(ui, draft.target.kind_badge(), kind_col);
                                        if is_active {
                                            pill(ui, "✓ Active", theme::ok());
                                        }
                                    });

                                    ui.add_space(6.0);

                                    // Row 2: Action buttons cleanly wrapped
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if !is_active {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Activate target")
                                                            .color(theme::on_accent())
                                                            .size(12.0)
                                                            .strong(),
                                                    )
                                                    .fill(theme::accent())
                                                    .stroke(Stroke::NONE)
                                                    .rounding(Rounding::same(6.0))
                                                    .min_size(Vec2::new(0.0, 26.0)),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                if state.dirty {
                                                    action = Some(TargetsAction::SaveDraft(draft.clone()));
                                                } else {
                                                    action = Some(TargetsAction::Activate(draft.id.clone()));
                                                }
                                            }
                                        }
                                        if state.dirty {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Save changes")
                                                            .color(theme::on_accent())
                                                            .size(12.0)
                                                            .strong(),
                                                    )
                                                    .fill(theme::ok())
                                                    .stroke(Stroke::NONE)
                                                    .rounding(Rounding::same(6.0))
                                                    .min_size(Vec2::new(0.0, 26.0)),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                action = Some(TargetsAction::SaveDraft(draft.clone()));
                                                state.dirty = false;
                                            }
                                        }
                                        let probing_this =
                                            state.probing.as_deref() == Some(draft.id.as_str());
                                        if ui
                                            .add_enabled(
                                                !probing_this,
                                                egui::Button::new(
                                                    RichText::new(if probing_this {
                                                        "Testing…"
                                                    } else {
                                                        "Test connection"
                                                    })
                                                    .color(theme::text())
                                                    .size(12.0),
                                                )
                                                .fill(theme::card_elevated())
                                                .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
                                                .rounding(Rounding::same(6.0))
                                                .min_size(Vec2::new(0.0, 26.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            state.probing = Some(draft.id.clone());
                                            action = Some(TargetsAction::TestConnection(draft.clone()));
                                        }
                                        if !is_builtin {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Delete")
                                                            .color(theme::danger())
                                                            .size(12.0),
                                                    )
                                                    .fill(theme::badge_fill(theme::danger()))
                                                    .stroke(Stroke::new(1.0_f32, theme::danger()))
                                                    .rounding(Rounding::same(6.0))
                                                    .min_size(Vec2::new(0.0, 26.0)),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                action = Some(TargetsAction::Delete(draft.id.clone()));
                                            }
                                        }
                                    });

                                    // Probe feedback strip
                                    if let Some(res) = state.probe_results.get(&draft.id) {
                                        ui.add_space(8.0);
                                        let col = if res.ok { theme::ok() } else { theme::danger() };
                                        Frame::none()
                                            .fill(theme::badge_fill(col))
                                            .stroke(Stroke::new(1.0_f32, col))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(9.0, 6.0))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {} ({} ms)",
                                                        if res.ok { "✓" } else { "!" },
                                                        res.summary,
                                                        res.latency_ms
                                                    ))
                                                    .color(col)
                                                    .size(11.5),
                                                );
                                            });
                                    }

                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.add_space(8.0);

                                    // Common fields
                                    field_label(ui, "Target Name");
                                    if ui::text_edit(
                                        ui,
                                        &mut draft.name,
                                        TextEditSpec::singleline().hint("e.g. Prod VM or Tailscale Mac"),
                                    )
                                    .changed()
                                    {
                                        state.dirty = true;
                                    }
                                    ui.add_space(6.0);

                                    field_label(ui, "Description");
                                    if ui::text_edit(
                                        ui,
                                        &mut draft.description,
                                        TextEditSpec::singleline().hint("Short note shown in target roster"),
                                    )
                                    .changed()
                                    {
                                        state.dirty = true;
                                    }
                                    ui.add_space(8.0);

                                    // Target-specific configuration
                                    match &mut draft.target {
                                        ExecutionTargetKind::Local => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Direct local execution in workspace:\n{}",
                                                    workspace_dir.display()
                                                ))
                                                .color(theme::text_secondary())
                                                .monospace()
                                                .size(11.5),
                                            );
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(
                                                    "Zero overhead, full host tooling, MCP servers, and native PTY terminal.",
                                                )
                                                .color(theme::dim())
                                                .size(11.5),
                                            );
                                        }
                                        ExecutionTargetKind::LocalSandbox {
                                            backend,
                                            network,
                                            writable_cwd,
                                        } => {
                                            field_label(ui, "Sandbox Runtime");
                                            ui.horizontal_wrapped(|ui| {
                                                let choices = [
                                                    ("Auto", 0u8),
                                                    ("bwrap", 1),
                                                    ("Docker", 2),
                                                    ("Podman", 3),
                                                ];
                                                let cur = match backend {
                                                    SandboxBackend::Auto => 0,
                                                    SandboxBackend::Bubblewrap => 1,
                                                    SandboxBackend::Docker { .. } => 2,
                                                    SandboxBackend::Podman { .. } => 3,
                                                };
                                                for (lbl, idx) in choices {
                                                    if ui
                                                        .selectable_label(cur == idx, lbl)
                                                        .clicked()
                                                    {
                                                        *backend = match idx {
                                                            1 => SandboxBackend::Bubblewrap,
                                                            2 => SandboxBackend::Docker {
                                                                image: "alpine:3.20".into(),
                                                            },
                                                            3 => SandboxBackend::Podman {
                                                                image: "alpine:3.20".into(),
                                                            },
                                                            _ => SandboxBackend::Auto,
                                                        };
                                                        state.dirty = true;
                                                    }
                                                }
                                            });
                                            if let SandboxBackend::Docker { image }
                                            | SandboxBackend::Podman { image } = backend
                                            {
                                                ui.add_space(6.0);
                                                field_label(ui, "Container Image");
                                                if ui::text_edit(
                                                    ui,
                                                    image,
                                                    TextEditSpec::singleline().hint("alpine:3.20").code(),
                                                )
                                                .changed()
                                                {
                                                    state.dirty = true;
                                                }
                                            }
                                            ui.add_space(6.0);
                                            if ui
                                                .checkbox(
                                                    writable_cwd,
                                                    "Allow writes inside workspace folder (outside paths always blocked)",
                                                )
                                                .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            if ui
                                                .checkbox(network, "Allow outbound network inside sandbox")
                                                .changed()
                                            {
                                                state.dirty = true;
                                            }
                                        }
                                        ExecutionTargetKind::RemoteSsh {
                                            host,
                                            user,
                                            port,
                                            remote_cwd,
                                            identity_file,
                                        } => {
                                            field_label(ui, "Host / Tailscale IP");
                                            if ui::text_edit(
                                                ui,
                                                host,
                                                TextEditSpec::singleline().hint("100.103.41.116 or build.example.com").code(),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            ui.add_space(6.0);

                                            ui.horizontal(|ui| {
                                                let half = ((ui.available_width() - 8.0) * 0.65).max(120.0);
                                                ui.vertical(|ui| {
                                                    ui.set_width(half);
                                                    field_label(ui, "SSH User");
                                                    if ui::text_edit(
                                                        ui,
                                                        user,
                                                        TextEditSpec::singleline().hint("dusan").code(),
                                                    )
                                                    .changed()
                                                    {
                                                        state.dirty = true;
                                                    }
                                                });
                                                ui.vertical(|ui| {
                                                    field_label(ui, "Port");
                                                    let mut port_str = port.to_string();
                                                    if ui::text_edit(
                                                        ui,
                                                        &mut port_str,
                                                        TextEditSpec::singleline().hint("22").code(),
                                                    )
                                                    .changed()
                                                    {
                                                        if let Ok(p) = port_str.trim().parse::<u16>() {
                                                            *port = p;
                                                            state.dirty = true;
                                                        }
                                                    }
                                                });
                                            });
                                            ui.add_space(6.0);

                                            field_label(ui, "Remote Working Directory (optional)");
                                            if ui::text_edit(
                                                ui,
                                                remote_cwd,
                                                TextEditSpec::singleline().hint("/home/dusan/project").code(),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            ui.add_space(6.0);

                                            field_label(ui, "Identity File (optional, blank = ssh-agent / default)");
                                            if ui::text_edit(
                                                ui,
                                                identity_file,
                                                TextEditSpec::singleline().hint("~/.ssh/id_ed25519").code(),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                        }
                                        ExecutionTargetKind::RemoteAuraServe {
                                            url,
                                            token_env,
                                            token,
                                        } => {
                                            field_label(ui, "aura-serve URL (LAN or Tailscale)");
                                            if ui::text_edit(
                                                ui,
                                                url,
                                                TextEditSpec::singleline().hint("https://100.103.41.116:7337").code(),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            ui.add_space(6.0);

                                            field_label(ui, "Token Env Var (optional)");
                                            if ui::text_edit(
                                                ui,
                                                token_env,
                                                TextEditSpec::singleline().hint("AURA_SERVE_TOKEN").code(),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                            ui.add_space(6.0);

                                            field_label(ui, "Inline Token (optional, blank reads ~/.aura/server-token)");
                                            if ui::text_edit(
                                                ui,
                                                token,
                                                TextEditSpec::singleline()
                                                    .hint("(leave blank to use ~/.aura/server-token)")
                                                    .password(true),
                                            )
                                            .changed()
                                            {
                                                state.dirty = true;
                                            }
                                        }
                                    }

                                    if let Some(msg) = &state.notice {
                                        ui.add_space(8.0);
                                        ui.label(
                                            RichText::new(msg)
                                                .color(theme::quad_colors()[0])
                                                .size(11.5),
                                        );
                                    }
                                }
                            });
                        });
                    },
                );
            });
        });

    state.open = open_flag;
    action
}

fn field_label(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(theme::dim()).size(11.0).strong());
    ui.add_space(2.0);
}

fn runtime_chip(ui: &mut Ui, name: &str, ok: bool) {
    let col = if ok { theme::ok() } else { theme::faint() };
    let sym = if ok { "✓" } else { "○" };
    Frame::none()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0_f32, theme::border_subtle()))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(5.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{sym} {name}"))
                    .color(col)
                    .monospace()
                    .size(10.0),
            );
        });
}

fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(theme::badge_fill(color))
        .stroke(Stroke::new(1.0_f32, color))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).strong().size(10.5));
        });
}

fn target_color(kind: &ExecutionTargetKind) -> Color32 {
    let q = theme::quad_colors();
    match kind {
        ExecutionTargetKind::Local => theme::ok(),
        ExecutionTargetKind::LocalSandbox { .. } => q[1],
        ExecutionTargetKind::RemoteSsh { .. } => q[0],
        ExecutionTargetKind::RemoteAuraServe { .. } => q[3],
    }
}

fn target_row(
    ui: &mut Ui,
    prof: &ExecutionTargetProfile,
    is_active: bool,
    is_selected: bool,
) -> egui::Response {
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if is_selected {
            theme::card_elevated()
        } else if resp.hovered() {
            theme::card()
        } else {
            theme::panel()
        };
        let stroke_col = if is_selected {
            theme::border_strong()
        } else {
            theme::border_subtle()
        };
        p.rect(rect, Rounding::same(7.0), bg, Stroke::new(1.0_f32, stroke_col));

        let dot_col = target_color(&prof.target);
        if is_active {
            p.rect_filled(
                egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, 30.0)),
                Rounding::same(1.5),
                dot_col,
            );
        }

        let clip = rect.shrink2(Vec2::new(10.0, 4.0));
        let cp = p.with_clip_rect(clip);
        let badge = prof.target.kind_badge();
        let badge_g = cp.layout_no_wrap(
            badge.to_string(),
            egui::FontId::proportional(10.0),
            dot_col,
        );
        let badge_w = badge_g.size().x + 10.0;
        let badge_rect = egui::Rect::from_min_size(
            egui::pos2(clip.max.x - badge_w, clip.min.y + 4.0),
            Vec2::new(badge_w, 16.0),
        );
        cp.rect_filled(badge_rect, Rounding::same(4.0), theme::badge_fill(dot_col));
        cp.galley(
            egui::pos2(badge_rect.min.x + 5.0, badge_rect.min.y + 2.0),
            badge_g,
            dot_col,
        );

        let name_clip = egui::Rect::from_min_max(
            clip.min,
            egui::pos2((badge_rect.min.x - 6.0).max(clip.min.x + 20.0), clip.max.y),
        );
        let title_str = if is_active {
            format!("● {}", prof.name)
        } else {
            prof.name.clone()
        };
        let np = p.with_clip_rect(name_clip);
        let name_g = np.layout_no_wrap(title_str, egui::FontId::proportional(12.2), theme::text());
        np.galley(egui::pos2(clip.min.x, clip.min.y + 4.0), name_g, theme::text());

        let sub_g = cp.layout_no_wrap(
            prof.target.status_label(),
            egui::FontId::monospace(10.5),
            theme::dim(),
        );
        cp.galley(egui::pos2(clip.min.x, clip.min.y + 23.0), sub_g, theme::dim());
    }
    resp
}

fn whoami_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}
