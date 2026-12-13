//! Execution Targets & Opt-In Permission Presets.
//!
//! Default is ALWAYS `Local` + `FullAccess` (`auto_approve = true`), matching
//! owner-driven autonomous operation. Opt-in sandboxes (`bwrap`, `docker`,
//! `podman`), `Remote SSH`, and `Remote aura-serve` targets plus granular
//! `Confirm Mutating` / `Read-Only` presets live here so power users can point
//! Aura Harness straight at remote servers, Tailscale nodes, or isolated VMs
//! without local-first setup friction.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// Granular tool permission policy.
///
/// `FullAccess` is always the default (`auto_approve = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionPreset {
    /// Run all tools directly without confirmation prompts (default).
    #[default]
    FullAccess,
    /// Pause before mutating tools (`shell`, `write_file`, `edit_file`, `cmd_*`).
    ConfirmMutating,
    /// Block mutating tools outright; allow read-only inspection & subagents.
    ReadOnly,
}

impl PermissionPreset {
    pub const ALL: [PermissionPreset; 3] = [
        PermissionPreset::FullAccess,
        PermissionPreset::ConfirmMutating,
        PermissionPreset::ReadOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PermissionPreset::FullAccess => "Full Access",
            PermissionPreset::ConfirmMutating => "Confirm Mutating",
            PermissionPreset::ReadOnly => "Read-Only",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            PermissionPreset::FullAccess => "Full",
            PermissionPreset::ConfirmMutating => "Confirm",
            PermissionPreset::ReadOnly => "Read-Only",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            PermissionPreset::FullAccess => {
                "Default: shell, file edits, and plugins run immediately without approval prompts."
            }
            PermissionPreset::ConfirmMutating => {
                "Opt-in gate: read/search tools run free; shell, file writes, and cmd plugins pause for confirmation."
            }
            PermissionPreset::ReadOnly => {
                "Strict inspection mode: shell, write_file, edit_file, and cmd plugins are blocked."
            }
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            PermissionPreset::FullAccess => "full",
            PermissionPreset::ConfirmMutating => "confirm",
            PermissionPreset::ReadOnly => "readonly",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "full-access" | "full_access" | "auto" | "allow" => {
                Some(PermissionPreset::FullAccess)
            }
            "confirm" | "confirm-mutating" | "confirm_mutating" | "ask" | "gate" => {
                Some(PermissionPreset::ConfirmMutating)
            }
            "readonly" | "read-only" | "read_only" | "ro" | "inspect" => {
                Some(PermissionPreset::ReadOnly)
            }
            _ => None,
        }
    }

    pub fn auto_approve(self) -> bool {
        matches!(self, PermissionPreset::FullAccess)
    }

    pub fn is_read_only(self) -> bool {
        matches!(self, PermissionPreset::ReadOnly)
    }
}

/// Which local isolation backend to invoke when `ExecutionTargetKind::LocalSandbox` is chosen.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "runtime", rename_all = "kebab-case")]
pub enum SandboxBackend {
    /// Prefer `bwrap` (bubblewrap) when available, else `docker`, else `podman`.
    #[default]
    Auto,
    Bubblewrap,
    Docker {
        #[serde(default = "default_container_image")]
        image: String,
    },
    Podman {
        #[serde(default = "default_container_image")]
        image: String,
    },
}

fn default_container_image() -> String {
    "alpine:3.20".to_string()
}

fn default_true() -> bool {
    true
}

fn default_ssh_port() -> u16 {
    22
}

/// Where built-in shell & file tools execute.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExecutionTargetKind {
    /// Direct host execution (default).
    #[default]
    Local,
    /// Strictly opt-in local workspace jail (`bwrap`, `docker`, or `podman`).
    LocalSandbox {
        #[serde(default)]
        backend: SandboxBackend,
        #[serde(default = "default_true")]
        network: bool,
        #[serde(default = "default_true")]
        writable_cwd: bool,
    },
    /// Execute directly on a remote Linux/macOS/Tailscale machine over SSH.
    RemoteSsh {
        host: String,
        #[serde(default)]
        user: String,
        #[serde(default = "default_ssh_port")]
        port: u16,
        #[serde(default)]
        remote_cwd: String,
        #[serde(default)]
        identity_file: String,
    },
    /// Connect directly to a remote `aura serve` daemon over LAN or Tailscale.
    RemoteAuraServe {
        url: String,
        #[serde(default)]
        token_env: String,
        #[serde(default)]
        token: String,
    },
}

impl ExecutionTargetKind {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            ExecutionTargetKind::Local => "Local",
            ExecutionTargetKind::LocalSandbox { .. } => "Sandbox",
            ExecutionTargetKind::RemoteSsh { .. } => "SSH",
            ExecutionTargetKind::RemoteAuraServe { .. } => "aura-serve",
        }
    }

    pub fn is_local_direct(&self) -> bool {
        matches!(self, ExecutionTargetKind::Local)
    }

    pub fn status_label(&self) -> String {
        match self {
            ExecutionTargetKind::Local => "Local".to_string(),
            ExecutionTargetKind::LocalSandbox { backend, .. } => match backend {
                SandboxBackend::Auto => "Sandbox".to_string(),
                SandboxBackend::Bubblewrap => "Sandbox (bwrap)".to_string(),
                SandboxBackend::Docker { .. } => "Sandbox (docker)".to_string(),
                SandboxBackend::Podman { .. } => "Sandbox (podman)".to_string(),
            },
            ExecutionTargetKind::RemoteSsh { host, user, .. } => {
                let h = host.trim();
                if h.is_empty() {
                    "SSH (unset)".to_string()
                } else if user.trim().is_empty() {
                    format!("ssh://{h}")
                } else {
                    format!("ssh://{}@{h}", user.trim())
                }
            }
            ExecutionTargetKind::RemoteAuraServe { url, .. } => {
                let trimmed = url
                    .trim()
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .trim_end_matches('/');
                if trimmed.is_empty() {
                    "aura-serve (unset)".to_string()
                } else {
                    format!("serve://{trimmed}")
                }
            }
        }
    }

    /// Short system-prompt notice injected only when running off-host or sandboxed.
    pub fn prompt_notice(&self) -> Option<String> {
        match self {
            ExecutionTargetKind::Local => None,
            ExecutionTargetKind::LocalSandbox {
                network,
                writable_cwd,
                ..
            } => Some(format!(
                "[Execution target: Opt-in Local Sandbox (workspace-jailed, network: {}, workspace write: {}). Paths outside the project root are blocked.]",
                if *network { "on" } else { "off" },
                if *writable_cwd { "rw" } else { "ro" }
            )),
            ExecutionTargetKind::RemoteSsh {
                host,
                user,
                remote_cwd,
                ..
            } => {
                let dest = if user.trim().is_empty() {
                    host.trim().to_string()
                } else {
                    format!("{}@{}", user.trim(), host.trim())
                };
                let cwd_part = if remote_cwd.trim().is_empty() {
                    String::new()
                } else {
                    format!(" in {}", remote_cwd.trim())
                };
                Some(format!(
                    "[Execution target: Remote SSH ({dest}{cwd_part}). Built-in shell and file tools execute on the remote host.]"
                ))
            }
            ExecutionTargetKind::RemoteAuraServe { url, .. } => Some(format!(
                "[Execution target: Remote aura-serve ({}). Shell and workspace requests route to the remote daemon.]",
                url.trim()
            )),
        }
    }
}

/// Named saved target profile in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionTargetProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub target: ExecutionTargetKind,
    #[serde(default)]
    pub permission: PermissionPreset,
}

pub fn default_target_id() -> String {
    "local-full".to_string()
}

pub fn default_targets() -> Vec<ExecutionTargetProfile> {
    vec![
        ExecutionTargetProfile {
            id: "local-full".into(),
            name: "Local Host".into(),
            description: "Direct native host execution with full access (default).".into(),
            target: ExecutionTargetKind::Local,
            permission: PermissionPreset::FullAccess,
        },
        ExecutionTargetProfile {
            id: "local-sandbox".into(),
            name: "Local Sandbox".into(),
            description: "Opt-in workspace jail (bwrap/docker/podman); blocks path escapes outside the project root.".into(),
            target: ExecutionTargetKind::LocalSandbox {
                backend: SandboxBackend::Auto,
                network: true,
                writable_cwd: true,
            },
            permission: PermissionPreset::ConfirmMutating,
        },
    ]
}

/// Availability of local sandbox container/namespace tools on `$PATH`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SandboxRuntimes {
    pub bwrap: bool,
    pub docker: bool,
    pub podman: bool,
}

impl SandboxRuntimes {
    pub fn any(&self) -> bool {
        self.bwrap || self.docker || self.podman
    }
}

pub fn which_binary(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(md) = std::fs::metadata(&candidate) {
                    if md.permissions().mode() & 0o111 != 0 {
                        return true;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                return true;
            }
        }
    }
    false
}

pub fn detect_sandbox_runtimes() -> SandboxRuntimes {
    SandboxRuntimes {
        bwrap: which_binary("bwrap"),
        docker: which_binary("docker"),
        podman: which_binary("podman"),
    }
}

/// Shell-safe POSIX single-quoted literal.
pub fn sh_single_quote(s: &str) -> String {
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

/// Build `bwrap` argv confining writes to `cwd` (when `writable_cwd` is true)
/// and keeping the rest of `/` read-only.
pub fn build_bwrap_args(
    command: &str,
    cwd: &Path,
    network: bool,
    writable_cwd: bool,
) -> Vec<String> {
    let cwd_str = if cwd.as_os_str().is_empty() {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .to_string_lossy()
            .into_owned()
    } else {
        cwd.to_string_lossy().into_owned()
    };

    let mut args = vec![
        "--ro-bind".into(),
        "/".into(),
        "/".into(),
        "--dev".into(),
        "/dev".into(),
        "--proc".into(),
        "/proc".into(),
        "--tmpfs".into(),
        "/tmp".into(),
        "--die-with-parent".into(),
    ];
    if !network {
        args.push("--unshare-net".into());
    }
    if writable_cwd {
        args.push("--bind".into());
        args.push(cwd_str.clone());
        args.push(cwd_str.clone());
    }
    args.push("--chdir".into());
    args.push(cwd_str);
    args.push("/bin/sh".into());
    args.push("-c".into());
    args.push(command.to_string());
    args
}

/// Build `docker` / `podman` argv mounting `cwd` into `/workspace`.
pub fn build_container_args(
    command: &str,
    cwd: &Path,
    image: &str,
    network: bool,
    writable_cwd: bool,
) -> Vec<String> {
    let cwd_str = if cwd.as_os_str().is_empty() {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .to_string_lossy()
            .into_owned()
    } else {
        cwd.to_string_lossy().into_owned()
    };
    let mount_mode = if writable_cwd { "rw" } else { "ro" };
    let img = if image.trim().is_empty() {
        default_container_image()
    } else {
        image.trim().to_string()
    };

    let mut args = vec![
        "run".into(),
        "--rm".into(),
        "-v".into(),
        format!("{cwd_str}:/workspace:{mount_mode}"),
        "-w".into(),
        "/workspace".into(),
    ];
    if !network {
        args.push("--network=none".into());
    }
    args.push(img);
    args.push("/bin/sh".into());
    args.push("-c".into());
    args.push(command.to_string());
    args
}

/// Build non-interactive `ssh` argv for running `remote_cmd` on a remote host.
pub fn build_ssh_args(
    host: &str,
    user: &str,
    port: u16,
    remote_cwd: &str,
    identity_file: &str,
    remote_cmd: &str,
) -> Result<Vec<String>> {
    let host = host.trim();
    if host.is_empty() {
        return Err(Error::Invalid("Remote SSH target has no host configured".into()));
    }
    let mut args = vec![
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=8".into(),
        "-o".into(),
        "StrictHostKeyChecking=accept-new".into(),
    ];
    if port != 0 && port != 22 {
        args.push("-p".into());
        args.push(port.to_string());
    }
    if !identity_file.trim().is_empty() {
        args.push("-i".into());
        args.push(identity_file.trim().to_string());
    }
    let dest = if user.trim().is_empty() {
        host.to_string()
    } else {
        format!("{}@{host}", user.trim())
    };
    args.push(dest);

    let wrapped = if remote_cwd.trim().is_empty() {
        remote_cmd.to_string()
    } else {
        format!("cd {} && {remote_cmd}", sh_single_quote(remote_cwd.trim()))
    };
    args.push(wrapped);
    Ok(args)
}

/// Resolve `path` while strictly confining it inside `cwd` for `LocalSandbox` file ops.
/// Rejects `..` escapes, symlinks pointing outside `cwd`, and foreign absolute paths.
pub fn resolve_sandboxed_path(cwd: &Path, path: &str) -> Result<PathBuf> {
    let base_raw = if cwd.as_os_str().is_empty() {
        std::env::current_dir().map_err(|e| Error::Invalid(format!("cwd: {e}")))?
    } else {
        cwd.to_path_buf()
    };
    let base = std::fs::canonicalize(&base_raw).unwrap_or(base_raw);

    let joined = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        base.join(path)
    };

    // Normalize lexical components first (`..` collapses cleanly).
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::Prefix(p) => normalized.push(p.as_os_str()),
            Component::RootDir => normalized.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(s) => normalized.push(s),
        }
    }

    // Canonicalize the deepest existing ancestor so symlinks cannot escape the jail.
    let mut probe = normalized.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        if let Some(name) = probe.file_name() {
            tail.push(name.to_os_string());
        }
        let Some(parent) = probe.parent() else {
            break;
        };
        probe = parent;
    }
    let mut resolved = std::fs::canonicalize(probe).unwrap_or_else(|_| probe.to_path_buf());
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }

    if !resolved.starts_with(&base) {
        return Err(Error::Invalid(format!(
            "sandbox blocked path outside workspace root ({}): {}",
            base.display(),
            path
        )));
    }
    Ok(resolved)
}

/// Discovered SSH host entry from `~/.ssh/config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHostHint {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: u16,
    pub identity_file: Option<String>,
}

/// Parse `~/.ssh/config` contents into concrete (non-wildcard) SSH host hints.
pub fn parse_ssh_config_hosts(text: &str) -> Vec<SshHostHint> {
    let mut out = Vec::new();
    let mut cur: Option<SshHostHint> = None;

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                if let Some(prev) = cur.take() {
                    out.push(prev);
                }
                let alias = rest[0];
                if alias.contains('*') || alias.contains('?') || alias.starts_with('!') {
                    cur = None;
                } else {
                    cur = Some(SshHostHint {
                        alias: alias.to_string(),
                        hostname: None,
                        user: None,
                        port: 22,
                        identity_file: None,
                    });
                }
            }
            "hostname" => {
                if let Some(h) = cur.as_mut() {
                    h.hostname = Some(rest[0].to_string());
                }
            }
            "user" => {
                if let Some(h) = cur.as_mut() {
                    h.user = Some(rest[0].to_string());
                }
            }
            "port" => {
                if let Some(h) = cur.as_mut() {
                    if let Ok(p) = rest[0].parse::<u16>() {
                        h.port = p;
                    }
                }
            }
            "identityfile" => {
                if let Some(h) = cur.as_mut() {
                    h.identity_file = Some(rest[0].to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(prev) = cur.take() {
        out.push(prev);
    }
    out
}

pub fn discover_ssh_config_hosts() -> Vec<SshHostHint> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let path = PathBuf::from(home).join(".ssh").join("config");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_ssh_config_hosts(&text)
}

/// Resolve the bearer token for a `RemoteAuraServe` target: inline token -> env var -> `~/.aura/server-token`.
pub fn resolve_aura_serve_token(token: &str, token_env: &str) -> Option<String> {
    if !token.trim().is_empty() {
        return Some(token.trim().to_string());
    }
    if !token_env.trim().is_empty() {
        if let Ok(v) = std::env::var(token_env.trim()) {
            if !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(home).join(".aura").join("server-token");
        if let Ok(raw) = std::fs::read_to_string(p) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Live health probe result for any execution target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetProbeResult {
    pub target_id: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub summary: String,
}

/// Verify connectivity / runtime readiness for an execution target.
pub async fn probe_target(
    target_id: &str,
    target: &ExecutionTargetKind,
    cwd: &Path,
) -> TargetProbeResult {
    let start = Instant::now();
    let res: Result<String> = match target {
        ExecutionTargetKind::Local => {
            let dir = if cwd.as_os_str().is_empty() {
                std::env::current_dir()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| ".".into())
            } else {
                cwd.display().to_string()
            };
            Ok(format!("Local host ready · cwd: {dir}"))
        }
        ExecutionTargetKind::LocalSandbox {
            backend,
            network,
            writable_cwd,
        } => {
            let rt = detect_sandbox_runtimes();
            let chosen = match backend {
                SandboxBackend::Bubblewrap => {
                    if rt.bwrap {
                        Ok("bwrap")
                    } else {
                        Err(Error::Invalid("bwrap is not installed on $PATH".into()))
                    }
                }
                SandboxBackend::Docker { .. } => {
                    if rt.docker {
                        Ok("docker")
                    } else {
                        Err(Error::Invalid("docker is not installed on $PATH".into()))
                    }
                }
                SandboxBackend::Podman { .. } => {
                    if rt.podman {
                        Ok("podman")
                    } else {
                        Err(Error::Invalid("podman is not installed on $PATH".into()))
                    }
                }
                SandboxBackend::Auto => {
                    if rt.bwrap {
                        Ok("bwrap")
                    } else if rt.docker {
                        Ok("docker")
                    } else if rt.podman {
                        Ok("podman")
                    } else {
                        Err(Error::Invalid(
                            "no sandbox runtime found (install bwrap, docker, or podman)".into(),
                        ))
                    }
                }
            };
            chosen.map(|name| {
                format!(
                    "{name} ready · workspace {}, net {}",
                    if *writable_cwd { "rw" } else { "ro" },
                    if *network { "on" } else { "off" }
                )
            })
        }
        ExecutionTargetKind::RemoteSsh {
            host,
            user,
            port,
            remote_cwd,
            identity_file,
        } => match build_ssh_args(host, user, *port, remote_cwd, identity_file, "uname -sr && pwd")
        {
            Err(e) => Err(e),
            Ok(args) => {
                let mut cmd = tokio::process::Command::new("ssh");
                cmd.args(&args);
                match tokio::time::timeout(PROBE_TIMEOUT, cmd.output()).await {
                    Err(_) => Err(Error::Invalid("SSH probe timed out (8s)".into())),
                    Ok(Err(e)) => Err(Error::Invalid(format!("ssh spawn failed: {e}"))),
                    Ok(Ok(out)) if out.status.success() => {
                        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
                            .unwrap_or("")
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .collect();
                        Ok(format!("SSH connected · {}", lines.join(" · ")))
                    }
                    Ok(Ok(out)) => {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        Err(Error::Invalid(if err.is_empty() {
                            format!("ssh exited {}", out.status.code().unwrap_or(-1))
                        } else {
                            err
                        }))
                    }
                }
            }
        },
        ExecutionTargetKind::RemoteAuraServe {
            url,
            token_env,
            token,
        } => {
            let base = url.trim().trim_end_matches('/');
            if base.is_empty() {
                Err(Error::Invalid("aura-serve URL is empty".into()))
            } else {
                let client = match reqwest::Client::builder()
                    .timeout(PROBE_TIMEOUT)
                    .danger_accept_invalid_certs(true)
                    .build()
                {
                    Ok(c) => c,
                    Err(e) => {
                        return TargetProbeResult {
                            target_id: target_id.to_string(),
                            ok: false,
                            latency_ms: start.elapsed().as_millis() as u64,
                            summary: format!("http client: {e}"),
                        };
                    }
                };
                let bearer = resolve_aura_serve_token(token, token_env);
                let mut probe_urls = vec![
                    format!("{base}/health"),
                    format!("{base}/api/health"),
                    base.to_string(),
                ];
                if let Some(rest) = base.strip_prefix("https://") {
                    if rest.starts_with("127.0.0.1") || rest.starts_with("localhost") {
                        probe_urls.push(format!("http://{rest}/health"));
                        probe_urls.push(format!("http://{rest}"));
                    }
                }
                let mut last_err = String::from("unreachable");
                let mut success: Option<String> = None;
                for u in probe_urls {
                    let mut req = client.get(&u);
                    if let Some(ref tok) = bearer {
                        req = req.bearer_auth(tok);
                    }
                    match req.send().await {
                        Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 401 => {
                            let code = resp.status().as_u16();
                            if code == 401 {
                                last_err = format!("HTTP 401 Unauthorized at {u} (check token)");
                            } else {
                                success = Some(format!("aura-serve reachable · HTTP {code} ({u})"));
                                break;
                            }
                        }
                        Ok(resp) => {
                            last_err = format!("HTTP {} at {u}", resp.status().as_u16());
                        }
                        Err(e) => {
                            last_err = e.to_string();
                        }
                    }
                }
                success.ok_or_else(|| Error::Invalid(last_err))
            }
        }
    };

    let latency_ms = start.elapsed().as_millis() as u64;
    match res {
        Ok(summary) => TargetProbeResult {
            target_id: target_id.to_string(),
            ok: true,
            latency_ms,
            summary,
        },
        Err(e) => TargetProbeResult {
            target_id: target_id.to_string(),
            ok: false,
            latency_ms,
            summary: e.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_preserve_local_full_access() {
        assert_eq!(PermissionPreset::default(), PermissionPreset::FullAccess);
        assert!(PermissionPreset::FullAccess.auto_approve());
        assert!(!PermissionPreset::ConfirmMutating.auto_approve());
        assert!(PermissionPreset::ReadOnly.is_read_only());

        let targets = default_targets();
        assert_eq!(targets[0].id, "local-full");
        assert_eq!(targets[0].target, ExecutionTargetKind::Local);
        assert_eq!(targets[0].permission, PermissionPreset::FullAccess);
        assert!(matches!(
            targets[1].target,
            ExecutionTargetKind::LocalSandbox { .. }
        ));
    }

    #[test]
    fn permission_preset_slug_roundtrip() {
        for p in PermissionPreset::ALL {
            assert_eq!(PermissionPreset::from_slug(p.slug()), Some(p));
        }
        assert_eq!(PermissionPreset::from_slug("read-only"), Some(PermissionPreset::ReadOnly));
        assert_eq!(PermissionPreset::from_slug("unknown"), None);
    }

    #[test]
    fn sandbox_path_jail_allows_inside_and_blocks_escapes() {
        let dir = std::env::temp_dir().join(format!("aura-sandbox-jail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let nested = dir.join("src");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("main.rs"), "fn main() {}").unwrap();

        let ok_existing = resolve_sandboxed_path(&dir, "src/main.rs").unwrap();
        assert!(ok_existing.ends_with("src/main.rs"));

        let ok_new = resolve_sandboxed_path(&dir, "src/new_dir/file.txt").unwrap();
        assert!(ok_new.ends_with("src/new_dir/file.txt"));

        let escape_rel = resolve_sandboxed_path(&dir, "../../etc/passwd");
        assert!(escape_rel.is_err());

        let escape_abs = resolve_sandboxed_path(&dir, "/etc/passwd");
        assert!(escape_abs.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bwrap_and_container_builders_respect_network_and_rw_flags() {
        let cwd = Path::new("/tmp/proj");
        let bwrap = build_bwrap_args("ls -la", cwd, false, true);
        assert!(bwrap.contains(&"--ro-bind".to_string()));
        assert!(bwrap.contains(&"--unshare-net".to_string()));
        assert!(bwrap.contains(&"--bind".to_string()));
        assert_eq!(bwrap.last().map(String::as_str), Some("ls -la"));

        let bwrap_ro = build_bwrap_args("ls", cwd, true, false);
        assert!(!bwrap_ro.contains(&"--unshare-net".to_string()));
        assert!(!bwrap_ro.contains(&"--bind".to_string()));

        let docker = build_container_args("cargo test", cwd, "rust:1.82", false, false);
        assert!(docker.contains(&"--network=none".to_string()));
        assert!(docker.contains(&"/tmp/proj:/workspace:ro".to_string()));
        assert!(docker.contains(&"rust:1.82".to_string()));
    }

    #[test]
    fn ssh_builder_formats_host_port_cwd_and_rejects_empty_host() {
        assert!(build_ssh_args("", "dusan", 22, "", "", "pwd").is_err());

        let args = build_ssh_args(
            "100.103.41.116",
            "dusan",
            2222,
            "/home/dusan/my proj",
            "~/.ssh/id_ed25519",
            "git status",
        )
        .unwrap();
        assert!(args.contains(&"BatchMode=yes".to_string()));
        assert!(args.contains(&"-p".to_string()));
        assert!(args.contains(&"2222".to_string()));
        assert!(args.contains(&"-i".to_string()));
        assert!(args.contains(&"dusan@100.103.41.116".to_string()));
        assert_eq!(
            args.last().map(String::as_str),
            Some("cd '/home/dusan/my proj' && git status")
        );
    }

    #[test]
    fn parses_ssh_config_hosts_ignoring_wildcards() {
        let cfg = r#"
# comment
Host *
    ServerAliveInterval 60

Host asusmadre
    HostName 100.90.1.5
    User mom
    Port 2200
    IdentityFile ~/.ssh/asus

Host dev-vm
    HostName 10.0.0.42
"#;
        let hosts = parse_ssh_config_hosts(cfg);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "asusmadre");
        assert_eq!(hosts[0].hostname.as_deref(), Some("100.90.1.5"));
        assert_eq!(hosts[0].user.as_deref(), Some("mom"));
        assert_eq!(hosts[0].port, 2200);
        assert_eq!(hosts[1].alias, "dev-vm");
        assert_eq!(hosts[1].port, 22);
    }

    #[test]
    fn target_profile_toml_roundtrip() {
        let profile = ExecutionTargetProfile {
            id: "ssh-vm".into(),
            name: "Dev VM".into(),
            description: "Remote Rust builder".into(),
            target: ExecutionTargetKind::RemoteSsh {
                host: "100.10.20.30".into(),
                user: "dusan".into(),
                port: 22,
                remote_cwd: "/srv/app".into(),
                identity_file: String::new(),
            },
            permission: PermissionPreset::ConfirmMutating,
        };
        let encoded = toml::to_string(&profile).unwrap();
        let decoded: ExecutionTargetProfile = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, profile);
    }
}
