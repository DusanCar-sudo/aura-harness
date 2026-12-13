//! Built-in tools every harness has, no plugins required.
//!
//! `shell` is the star: it runs through `/bin/sh` so pipes, globs and
//! redirects work. The active permission preset controls mutating calls.
//! Read-only tools (`read_file`, `list_files`, `grep`, `glob`) run free.

use crate::api::ToolDef;
use crate::error::{Error, Result};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// Shell commands can legitimately be long-running; still capped.
pub const SHELL_TIMEOUT: Duration = Duration::from_secs(120);

const LIST_CAP: usize = 500;
const GREP_CAP: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinTool {
    Shell,
    ReadFile,
    WriteFile,
    EditFile,
    ListFiles,
    Grep,
    Glob,
    UpdateSteps,
    SpawnSubagent,
    GenerateImage,
    EditImage,
}

impl BuiltinTool {
    pub fn name(&self) -> &'static str {
        match self {
            BuiltinTool::Shell => "shell",
            BuiltinTool::ReadFile => "read_file",
            BuiltinTool::WriteFile => "write_file",
            BuiltinTool::EditFile => "edit_file",
            BuiltinTool::ListFiles => "list_files",
            BuiltinTool::Grep => "grep",
            BuiltinTool::Glob => "glob",
            BuiltinTool::UpdateSteps => "update_steps",
            BuiltinTool::SpawnSubagent => "spawn_subagent",
            BuiltinTool::GenerateImage => "generate_image",
            BuiltinTool::EditImage => "edit_image",
        }
    }

    /// Tools gated by Confirm Mutating and blocked by Read-Only.
    pub fn needs_approval(&self) -> bool {
        matches!(
            self,
            BuiltinTool::Shell | BuiltinTool::WriteFile | BuiltinTool::EditFile
        )
    }

    pub fn all() -> [BuiltinTool; 11] {
        [
            BuiltinTool::Shell,
            BuiltinTool::ReadFile,
            BuiltinTool::WriteFile,
            BuiltinTool::EditFile,
            BuiltinTool::ListFiles,
            BuiltinTool::Grep,
            BuiltinTool::Glob,
            BuiltinTool::UpdateSteps,
            BuiltinTool::SpawnSubagent,
            BuiltinTool::GenerateImage,
            BuiltinTool::EditImage,
        ]
    }

    pub fn def(&self) -> ToolDef {
        ToolDef {
            name: self.name().into(),
            description: self.description().into(),
            parameters: self.schema(),
        }
    }

    fn description(&self) -> &'static str {
        match self {
            BuiltinTool::Shell => "Run a shell command via /bin/sh (pipes, redirects, globs).",
            BuiltinTool::ReadFile => "Read a text file, with optional 1-based line offset and limit.",
            BuiltinTool::WriteFile => "Create or overwrite a file with exact content.",
            BuiltinTool::EditFile => "Replace exact text inside a file.",
            BuiltinTool::ListFiles => "List files and directories (optionally recursive).",
            BuiltinTool::Grep => "Search file contents for a regex pattern.",
            BuiltinTool::Glob => "Find files whose path matches a glob pattern (*, ?, **).",
            BuiltinTool::UpdateSteps => "Publish or update your live execution checklist (2-8 ordered steps with status: pending, in_progress, done, skipped, or failed).",
            BuiltinTool::SpawnSubagent => "Delegate an independent research or verification subtask to a focused subagent (optionally specifying role or model_id) and return its concise findings.",
            BuiltinTool::GenerateImage => "Generate a new image from a text prompt using local SDXS-512 (:8190), Gemini Image, or OpenAI and save the PNG to the Image Studio gallery.",
            BuiltinTool::EditImage => "Edit or restyle an existing local image file with a prompt (img2img) and save the resulting PNG to the Image Studio gallery.",
        }
    }

    fn schema(&self) -> Value {
        let str_prop = |desc: &str| {
            serde_json::json!({"type": "string", "description": desc})
        };
        match self {
            BuiltinTool::Shell => serde_json::json!({
                "type": "object",
                "properties": {"command": str_prop("Shell command to run")},
                "required": ["command"],
            }),
            BuiltinTool::ReadFile => serde_json::json!({
                "type": "object",
                "properties": {
                    "path": str_prop("File path to read"),
                    "offset": {"type": "integer", "minimum": 1, "description": "Skip lines before this 1-based line"},
                    "limit": {"type": "integer", "minimum": 1, "description": "Return at most this many lines"},
                },
                "required": ["path"],
            }),
            BuiltinTool::WriteFile => serde_json::json!({
                "type": "object",
                "properties": {
                    "path": str_prop("File path to write"),
                    "content": str_prop("Exact file content"),
                },
                "required": ["path", "content"],
            }),
            BuiltinTool::EditFile => serde_json::json!({
                "type": "object",
                "properties": {
                    "path": str_prop("File path to edit"),
                    "old_string": str_prop("Exact text to find"),
                    "new_string": str_prop("Replacement text"),
                    "replace_all": {"type": "boolean", "description": "Replace every occurrence (default false)"},
                },
                "required": ["path", "old_string", "new_string"],
            }),
            BuiltinTool::ListFiles => serde_json::json!({
                "type": "object",
                "properties": {
                    "path": str_prop("Directory to list (default: current directory)"),
                    "recursive": {"type": "boolean", "description": "List subdirectories too (default false)"},
                },
                "required": [],
            }),
            BuiltinTool::Grep => serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": str_prop("Regex pattern to search for"),
                    "path": str_prop("File or directory to search (default: current directory)"),
                    "glob": str_prop("Optional glob filter, e.g. *.rs"),
                },
                "required": ["pattern"],
            }),
            BuiltinTool::Glob => serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": str_prop("Glob pattern, e.g. src/**/*.rs"),
                    "path": str_prop("Directory to search (default: current directory)"),
                },
                "required": ["pattern"],
            }),
            BuiltinTool::UpdateSteps => serde_json::json!({
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "description": "Full ordered checklist of steps.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": str_prop("Short imperative step title"),
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "done", "skipped", "failed"],
                                }
                            },
                            "required": ["title", "status"],
                        }
                    }
                },
                "required": ["steps"],
            }),
            BuiltinTool::SpawnSubagent => serde_json::json!({
                "type": "object",
                "properties": {
                    "task": str_prop("Self-contained subtask brief and what verified output to return."),
                    "role": str_prop("Optional role name or agent profile id (e.g. Research Analyst)."),
                    "model_id": str_prop("Optional model id override; defaults to configured subagent model."),
                },
                "required": ["task"],
            }),
            BuiltinTool::GenerateImage => serde_json::json!({
                "type": "object",
                "properties": {
                    "prompt": str_prop("Detailed visual description of the image to generate."),
                    "negative_prompt": str_prop("Optional elements to avoid."),
                    "size": str_prop("Dimensions as WIDTHxHEIGHT, e.g. 512x512 or 1024x1024."),
                    "backend": str_prop("Backend: local (SDXS-512 :8190, default), gemini, openai, or custom URL."),
                },
                "required": ["prompt"],
            }),
            BuiltinTool::EditImage => serde_json::json!({
                "type": "object",
                "properties": {
                    "source_path": str_prop("Path to the source image file to edit."),
                    "prompt": str_prop("Editing instruction describing what to change or restyle."),
                    "strength": {"type": "number", "description": "Edit strength 0.1..0.95 (default 0.65)."},
                    "backend": str_prop("Backend: local (SDXS-512 :8190, default) or gemini."),
                },
                "required": ["source_path", "prompt"],
            }),
        }
    }

    /// Execute with the raw JSON arguments the model produced. Relative paths
    /// and the shell resolve against `cwd`; an empty `cwd` means the process's.
    pub async fn run(&self, arguments: &str, cwd: &Path) -> Result<String> {
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        let get = |key: &str| args.get(key).and_then(Value::as_str);
        match self {
            BuiltinTool::Shell => shell(get("command").unwrap_or(""), cwd).await,
            BuiltinTool::ReadFile => {
                read_file(
                    cwd,
                    get("path").unwrap_or("."),
                    args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize,
                    args.get("limit").and_then(Value::as_u64).unwrap_or(usize::MAX as u64) as usize,
                )
                .await
            }
            BuiltinTool::WriteFile => {
                write_file(
                    cwd,
                    get("path").unwrap_or(""),
                    get("content").unwrap_or(""),
                )
                .await
            }
            BuiltinTool::EditFile => {
                edit_file(
                    cwd,
                    get("path").unwrap_or(""),
                    get("old_string").unwrap_or(""),
                    get("new_string").unwrap_or(""),
                    args.get("replace_all").and_then(Value::as_bool).unwrap_or(false),
                )
                .await
            }
            BuiltinTool::ListFiles => {
                list_files(
                    cwd,
                    get("path").unwrap_or("."),
                    args.get("recursive").and_then(Value::as_bool).unwrap_or(false),
                )
                .await
            }
            BuiltinTool::Grep => {
                grep(
                    cwd,
                    get("pattern").unwrap_or(""),
                    get("path").unwrap_or("."),
                    get("glob"),
                )
                .await
            }
            BuiltinTool::Glob => {
                glob_files(cwd, get("pattern").unwrap_or(""), get("path").unwrap_or(".")).await
            }
            BuiltinTool::UpdateSteps => {
                let count = args
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                Ok(format!("Checklist updated ({count} steps)."))
            }
            BuiltinTool::SpawnSubagent => Err(Error::Invalid(
                "spawn_subagent must be executed through the agent loop".into(),
            )),
            BuiltinTool::GenerateImage => {
                let (w, h) = crate::images::parse_size(get("size").unwrap_or("512x512"));
                let req = crate::images::ImageRequest {
                    prompt: get("prompt").unwrap_or("").to_string(),
                    negative_prompt: get("negative_prompt").unwrap_or("").to_string(),
                    width: w,
                    height: h,
                    strength: 0.65,
                    source_image: None,
                    backend: crate::images::ImageBackend::from_name(get("backend").unwrap_or("local")),
                };
                let rec = crate::images::generate_or_edit(&reqwest::Client::new(), &req).await?;
                Ok(format!(
                    "Generated image saved to {} ({}x{}, {}, {} ms)",
                    rec.path.display(),
                    rec.width,
                    rec.height,
                    rec.backend,
                    rec.duration_ms
                ))
            }
            BuiltinTool::EditImage => {
                let src_raw = get("source_path").unwrap_or("");
                if src_raw.is_empty() {
                    return Err(Error::Invalid("edit_image requires source_path".into()));
                }
                let src = resolve(cwd, src_raw);
                let req = crate::images::ImageRequest {
                    prompt: get("prompt").unwrap_or("").to_string(),
                    negative_prompt: String::new(),
                    width: 512,
                    height: 512,
                    strength: args.get("strength").and_then(Value::as_f64).unwrap_or(0.65) as f32,
                    source_image: Some(src),
                    backend: crate::images::ImageBackend::from_name(get("backend").unwrap_or("local")),
                };
                let rec = crate::images::generate_or_edit(&reqwest::Client::new(), &req).await?;
                Ok(format!(
                    "Edited image saved to {} ({}, {} ms)",
                    rec.path.display(),
                    rec.backend,
                    rec.duration_ms
                ))
            }
        }
    }

    /// Execute a built-in tool on the specified `ExecutionTargetKind`.
    /// `Local` runs directly with zero overhead; `LocalSandbox`, `RemoteSsh`,
    /// and `RemoteAuraServe` route shell & file operations accordingly.
    pub async fn run_on_target(
        &self,
        arguments: &str,
        cwd: &Path,
        target: &crate::targets::ExecutionTargetKind,
    ) -> Result<String> {
        use crate::targets::ExecutionTargetKind;
        match target {
            ExecutionTargetKind::Local => self.run(arguments, cwd).await,
            ExecutionTargetKind::LocalSandbox {
                backend,
                network,
                writable_cwd,
            } => {
                self.run_sandboxed(arguments, cwd, backend, *network, *writable_cwd)
                    .await
            }
            ExecutionTargetKind::RemoteSsh {
                host,
                user,
                port,
                remote_cwd,
                identity_file,
            } => {
                self.run_remote_ssh(arguments, host, user, *port, remote_cwd, identity_file)
                    .await
            }
            ExecutionTargetKind::RemoteAuraServe {
                url,
                token_env,
                token,
            } => {
                self.run_remote_aura_serve(arguments, cwd, url, token_env, token)
                    .await
            }
        }
    }

    async fn run_sandboxed(
        &self,
        arguments: &str,
        cwd: &Path,
        backend: &crate::targets::SandboxBackend,
        network: bool,
        writable_cwd: bool,
    ) -> Result<String> {
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        let get = |key: &str| args.get(key).and_then(Value::as_str);
        match self {
            BuiltinTool::Shell => {
                shell_sandboxed(get("command").unwrap_or(""), cwd, backend, network, writable_cwd)
                    .await
            }
            BuiltinTool::ReadFile => {
                let safe = crate::targets::resolve_sandboxed_path(cwd, get("path").unwrap_or("."))?;
                read_file(
                    Path::new(""),
                    &safe.to_string_lossy(),
                    args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize,
                    args.get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(usize::MAX as u64) as usize,
                )
                .await
            }
            BuiltinTool::WriteFile => {
                if !writable_cwd {
                    return Err(Error::Invalid(
                        "sandbox workspace is read-only (enable writable workspace in Target Switcher)"
                            .into(),
                    ));
                }
                let path = get("path").unwrap_or("");
                if path.is_empty() {
                    return Err(Error::Invalid("write_file needs a path".into()));
                }
                let safe = crate::targets::resolve_sandboxed_path(cwd, path)?;
                write_file(Path::new(""), &safe.to_string_lossy(), get("content").unwrap_or(""))
                    .await
            }
            BuiltinTool::EditFile => {
                if !writable_cwd {
                    return Err(Error::Invalid(
                        "sandbox workspace is read-only (enable writable workspace in Target Switcher)"
                            .into(),
                    ));
                }
                let path = get("path").unwrap_or("");
                if path.is_empty() {
                    return Err(Error::Invalid("edit_file needs a path".into()));
                }
                let safe = crate::targets::resolve_sandboxed_path(cwd, path)?;
                edit_file(
                    Path::new(""),
                    &safe.to_string_lossy(),
                    get("old_string").unwrap_or(""),
                    get("new_string").unwrap_or(""),
                    args.get("replace_all")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .await
            }
            BuiltinTool::ListFiles => {
                let safe = crate::targets::resolve_sandboxed_path(cwd, get("path").unwrap_or("."))?;
                list_files(
                    Path::new(""),
                    &safe.to_string_lossy(),
                    args.get("recursive")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .await
            }
            BuiltinTool::Grep => {
                let safe = crate::targets::resolve_sandboxed_path(cwd, get("path").unwrap_or("."))?;
                grep(
                    Path::new(""),
                    get("pattern").unwrap_or(""),
                    &safe.to_string_lossy(),
                    get("glob"),
                )
                .await
            }
            BuiltinTool::Glob => {
                let safe = crate::targets::resolve_sandboxed_path(cwd, get("path").unwrap_or("."))?;
                glob_files(
                    Path::new(""),
                    get("pattern").unwrap_or(""),
                    &safe.to_string_lossy(),
                )
                .await
            }
            BuiltinTool::UpdateSteps
            | BuiltinTool::SpawnSubagent
            | BuiltinTool::GenerateImage
            | BuiltinTool::EditImage => self.run(arguments, cwd).await,
        }
    }

    async fn run_remote_ssh(
        &self,
        arguments: &str,
        host: &str,
        user: &str,
        port: u16,
        remote_cwd: &str,
        identity_file: &str,
    ) -> Result<String> {
        use crate::targets::sh_single_quote;
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        let get = |key: &str| args.get(key).and_then(Value::as_str);
        match self {
            BuiltinTool::Shell => {
                let cmd = get("command").unwrap_or("");
                ssh_exec(host, user, port, remote_cwd, identity_file, cmd, None).await
            }
            BuiltinTool::ReadFile => {
                let path = get("path").unwrap_or(".");
                let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(1).max(1);
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(10_000);
                let end = offset.saturating_add(limit).saturating_sub(1);
                let q = sh_single_quote(path);
                let cmd = format!(
                    "if [ -d {q} ]; then echo {q}' is a directory' >&2; exit 2; fi; \
                     sed -n '{offset},{end}p' {q} && printf '\\n[%s lines total]\\n' \"$(wc -l < {q})\""
                );
                ssh_exec(host, user, port, remote_cwd, identity_file, &cmd, None).await
            }
            BuiltinTool::WriteFile => {
                let path = get("path").unwrap_or("");
                if path.is_empty() {
                    return Err(Error::Invalid("write_file needs a path".into()));
                }
                let content = get("content").unwrap_or("");
                let q = sh_single_quote(path);
                let cmd = format!(
                    "mkdir -p \"$(dirname {q})\" && cat > {q} && printf 'wrote %s bytes to %s\\n' {} {q}",
                    content.len()
                );
                ssh_exec(
                    host,
                    user,
                    port,
                    remote_cwd,
                    identity_file,
                    &cmd,
                    Some(content.as_bytes()),
                )
                .await
            }
            BuiltinTool::EditFile => {
                let path = get("path").unwrap_or("");
                let old = get("old_string").unwrap_or("");
                if path.is_empty() || old.is_empty() {
                    return Err(Error::Invalid("edit_file needs path and old_string".into()));
                }
                let payload = serde_json::json!({
                    "path": path,
                    "old": old,
                    "new": get("new_string").unwrap_or(""),
                    "replace_all": args.get("replace_all").and_then(Value::as_bool).unwrap_or(false),
                })
                .to_string();
                let py = "python3 -c 'import json,sys; d=json.load(sys.stdin); p=d[\"path\"]; s=open(p,encoding=\"utf-8\").read(); c=s.count(d[\"old\"]); \
                          assert c>0, \"old_string not found in \"+p; \
                          out=s.replace(d[\"old\"],d[\"new\"]) if d[\"replace_all\"] else s.replace(d[\"old\"],d[\"new\"],1); \
                          open(p,\"w\",encoding=\"utf-8\").write(out); print(f\"edited {p}: {c} occurrence(s) replaced\")'";
                ssh_exec(
                    host,
                    user,
                    port,
                    remote_cwd,
                    identity_file,
                    py,
                    Some(payload.as_bytes()),
                )
                .await
            }
            BuiltinTool::ListFiles => {
                let path = get("path").unwrap_or(".");
                let recursive = args
                    .get("recursive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let q = sh_single_quote(path);
                let cmd = if recursive {
                    format!("find {q} -maxdepth 6 | sort | head -n {LIST_CAP}")
                } else {
                    format!("ls -la {q} | head -n {LIST_CAP}")
                };
                ssh_exec(host, user, port, remote_cwd, identity_file, &cmd, None).await
            }
            BuiltinTool::Grep => {
                let pattern = get("pattern").unwrap_or("");
                if pattern.is_empty() {
                    return Err(Error::Invalid("grep needs a pattern".into()));
                }
                let path = get("path").unwrap_or(".");
                let qp = sh_single_quote(pattern);
                let qpath = sh_single_quote(path);
                let glob_flag = get("glob")
                    .map(|g| format!(" --include={}", sh_single_quote(g)))
                    .unwrap_or_default();
                let cmd = format!(
                    "(command -v rg >/dev/null && rg -n --no-heading {qp} {qpath} || grep -rnE{glob_flag} {qp} {qpath}) | head -n {GREP_CAP}"
                );
                ssh_exec(host, user, port, remote_cwd, identity_file, &cmd, None).await
            }
            BuiltinTool::Glob => {
                let pattern = get("pattern").unwrap_or("");
                let path = get("path").unwrap_or(".");
                let qpath = sh_single_quote(path);
                let qpat = sh_single_quote(pattern);
                let cmd = format!(
                    "find {qpath} -path {qpat} -o -name {qpat} | sort | head -n {LIST_CAP}"
                );
                ssh_exec(host, user, port, remote_cwd, identity_file, &cmd, None).await
            }
            BuiltinTool::UpdateSteps
            | BuiltinTool::SpawnSubagent
            | BuiltinTool::GenerateImage
            | BuiltinTool::EditImage => {
                self.run(arguments, Path::new("")).await
            }
        }
    }

    async fn run_remote_aura_serve(
        &self,
        arguments: &str,
        cwd: &Path,
        url: &str,
        token_env: &str,
        token: &str,
    ) -> Result<String> {
        let base = url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(Error::Invalid(
                "Remote aura-serve target has no URL configured".into(),
            ));
        }
        if matches!(
            self,
            BuiltinTool::UpdateSteps
                | BuiltinTool::SpawnSubagent
                | BuiltinTool::GenerateImage
                | BuiltinTool::EditImage
        ) {
            return self.run(arguments, cwd).await;
        }
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        let command = match self {
            BuiltinTool::Shell => args
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => {
                return Err(Error::Invalid(format!(
                    "aura-serve remote target supports `shell` exec directly; use `shell` for {} on {base}",
                    self.name()
                )));
            }
        };
        let client = reqwest::Client::builder()
            .timeout(SHELL_TIMEOUT)
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|e| Error::Invalid(format!("http client: {e}")))?;
        let bearer = crate::targets::resolve_aura_serve_token(token, token_env);
        let endpoint = format!("{base}/api/exec");
        let mut req = client.post(&endpoint).json(&serde_json::json!({
            "command": command,
            "cwd": cwd.to_string_lossy(),
        }));
        if let Some(tok) = bearer {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Invalid(format!("aura-serve {endpoint}: {e}")))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(Error::Invalid(format!(
                "aura-serve {endpoint} returned HTTP {}: {}",
                status.as_u16(),
                body.trim()
            )));
        }
        if let Ok(json) = serde_json::from_str::<Value>(&body) {
            if let Some(out) = json.get("output").and_then(Value::as_str) {
                return Ok(out.to_string());
            }
            if let Some(stdout) = json.get("stdout").and_then(Value::as_str) {
                let stderr = json.get("stderr").and_then(Value::as_str).unwrap_or("");
                let mut combined = stdout.to_string();
                if !stderr.is_empty() {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str("[stderr]\n");
                    combined.push_str(stderr);
                }
                return Ok(if combined.is_empty() {
                    "[no output]".into()
                } else {
                    combined
                });
            }
        }
        Ok(if body.is_empty() {
            "[no output]".into()
        } else {
            body
        })
    }
}

fn child_command(prog: &str, args: &[&str]) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(prog);
    cmd.args(args)
        .env_clear()
        .envs(crate::child_env().iter().map(|(k, v)| (k.clone(), v.clone())));
    cmd
}

/// Resolve a model-supplied path: relative paths hang off `cwd`, absolute ones win.
fn resolve(cwd: &Path, path: &str) -> std::path::PathBuf {
    // `components()` drops interior `.`, so "." names the folder itself, not `<cwd>/.`.
    cwd.join(path).components().collect()
}

/// Run a shell command through /bin/sh so pipes and redirects behave.
pub async fn shell(command: &str, cwd: &Path) -> Result<String> {
    let mut cmd = child_command("/bin/sh", &["-c", command]);
    if !cwd.as_os_str().is_empty() {
        cmd.current_dir(cwd);
    }
    let output = tokio::time::timeout(SHELL_TIMEOUT, cmd.output())
        .await
        .map_err(|_| Error::Invalid("shell command timed out".into()))?
        .map_err(|e| Error::Invalid(format!("shell (in {}): {e}", cwd.display())))?;

    let mut out = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.stderr.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("[stderr]\n");
        out.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    if !output.status.success() {
        out.push_str(&format!(
            "\n[exit code: {}]",
            output.status.code().unwrap_or(-1)
        ));
    }
    if out.is_empty() {
        out.push_str("[no output]");
    }
    Ok(out)
}

async fn shell_sandboxed(
    command: &str,
    cwd: &Path,
    backend: &crate::targets::SandboxBackend,
    network: bool,
    writable_cwd: bool,
) -> Result<String> {
    use crate::targets::{build_bwrap_args, build_container_args, detect_sandbox_runtimes, SandboxBackend};

    let rt = detect_sandbox_runtimes();
    let (prog, argv) = match backend {
        SandboxBackend::Bubblewrap => {
            if !rt.bwrap {
                return Err(Error::Invalid("bwrap is not installed on $PATH".into()));
            }
            ("bwrap", build_bwrap_args(command, cwd, network, writable_cwd))
        }
        SandboxBackend::Docker { image } => {
            if !rt.docker {
                return Err(Error::Invalid("docker is not installed on $PATH".into()));
            }
            ("docker", build_container_args(command, cwd, image, network, writable_cwd))
        }
        SandboxBackend::Podman { image } => {
            if !rt.podman {
                return Err(Error::Invalid("podman is not installed on $PATH".into()));
            }
            ("podman", build_container_args(command, cwd, image, network, writable_cwd))
        }
        SandboxBackend::Auto => {
            if rt.bwrap {
                ("bwrap", build_bwrap_args(command, cwd, network, writable_cwd))
            } else if rt.docker {
                ("docker", build_container_args(command, cwd, "alpine:3.20", network, writable_cwd))
            } else if rt.podman {
                ("podman", build_container_args(command, cwd, "alpine:3.20", network, writable_cwd))
            } else {
                return Err(Error::Invalid(
                    "no local sandbox runtime found (install bwrap, docker, or podman)".into(),
                ));
            }
        }
    };

    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let mut cmd = child_command(prog, &arg_refs);
    let output = tokio::time::timeout(SHELL_TIMEOUT, cmd.output())
        .await
        .map_err(|_| Error::Invalid("sandboxed shell command timed out".into()))?
        .map_err(|e| Error::Invalid(format!("sandbox ({prog}): {e}")))?;
    Ok(format_process_output(&output))
}

async fn ssh_exec(
    host: &str,
    user: &str,
    port: u16,
    remote_cwd: &str,
    identity_file: &str,
    remote_cmd: &str,
    stdin_bytes: Option<&[u8]>,
) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    let argv = crate::targets::build_ssh_args(host, user, port, remote_cwd, identity_file, remote_cmd)?;
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let mut cmd = child_command("ssh", &arg_refs);
    if let Ok(sock) = std::env::var("SSH_AUTH_SOCK") {
        cmd.env("SSH_AUTH_SOCK", sock);
    }
    if stdin_bytes.is_some() {
        cmd.stdin(std::process::Stdio::piped());
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| Error::Invalid(format!("ssh ({host}): {e}")))?;
    if let Some(bytes) = stdin_bytes {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(bytes)
                .await
                .map_err(|e| Error::Invalid(format!("ssh stdin: {e}")))?;
        }
    }
    let output = tokio::time::timeout(SHELL_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| Error::Invalid(format!("ssh ({host}) timed out")))?
        .map_err(|e| Error::Invalid(format!("ssh ({host}): {e}")))?;
    Ok(format_process_output(&output))
}

fn format_process_output(output: &std::process::Output) -> String {
    let mut out = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.stderr.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("[stderr]\n");
        out.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    if !output.status.success() {
        out.push_str(&format!(
            "\n[exit code: {}]",
            output.status.code().unwrap_or(-1)
        ));
    }
    if out.is_empty() {
        out.push_str("[no output]");
    }
    out
}

async fn read_file(cwd: &Path, path: &str, offset: usize, limit: usize) -> Result<String> {
    let p = resolve(cwd, path);
    let p = p.as_path();
    if p.is_dir() {
        return Err(Error::Invalid(format!("{path} is a directory")));
    }
    let bytes = tokio::fs::read(p)
        .await
        .map_err(|e| Error::Invalid(format!("read {path}: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::Invalid(format!("{path} is not valid UTF-8 text")))?;
    let lines: Vec<&str> = text.lines().collect();
    let start = offset.saturating_sub(1).min(lines.len());
    let end = (start + limit).min(lines.len());
    let mut out = lines[start..end].join("\n");
    out.push_str(&format!("\n[{} lines total]", lines.len()));
    Ok(out)
}

async fn write_file(cwd: &Path, path: &str, content: &str) -> Result<String> {
    if path.is_empty() {
        return Err(Error::Invalid("write_file needs a path".into()));
    }
    let p = resolve(cwd, path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
    }
    tokio::fs::write(&p, content)
        .await
        .map_err(|e| Error::Invalid(format!("write {path}: {e}")))?;
    Ok(format!("wrote {} bytes to {}", content.len(), path))
}

async fn edit_file(cwd: &Path, path: &str, old: &str, new: &str, replace_all: bool) -> Result<String> {
    if path.is_empty() {
        return Err(Error::Invalid("edit_file needs a path".into()));
    }
    if old.is_empty() {
        return Err(Error::Invalid("old_string must not be empty".into()));
    }
    let full = resolve(cwd, path);
    let bytes = tokio::fs::read(&full)
        .await
        .map_err(|e| Error::Invalid(format!("read {path}: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::Invalid(format!("{path} is not valid UTF-8 text")))?;
    let count = text.matches(old).count();
    if count == 0 {
        return Err(Error::Invalid(format!("old_string not found in {path}")));
    }
    let replaced = if replace_all {
        text.replace(old, new)
    } else {
        text.replacen(old, new, 1)
    };
    tokio::fs::write(&full, replaced)
        .await
        .map_err(|e| Error::Invalid(format!("write {path}: {e}")))?;
    Ok(format!("edited {path}: {count} occurrence(s) replaced"))
}

async fn list_files(cwd: &Path, path: &str, recursive: bool) -> Result<String> {
    let root = resolve(cwd, path);
    let root = root.as_path();
    if !root.exists() {
        return Err(Error::Invalid(format!("{path} does not exist")));
    }
    let mut lines: Vec<String> = Vec::new();
    if recursive {
        for entry in walkdir::WalkDir::new(root)
            .sort_by_file_name()
            .into_iter()
            .filter_map(|e| e.ok())
            .take(LIST_CAP)
        {
            let md = entry.metadata().ok();
            let kind = if entry.file_type().is_dir() {
                "dir "
            } else {
                "file"
            };
            let size = md.map(|m| m.len()).unwrap_or(0);
            let name = entry.file_name().to_string_lossy();
            lines.push(format!("{kind} {size:>10} {name}"));
        }
    } else {
        let mut rd = tokio::fs::read_dir(root)
            .await
            .map_err(|e| Error::Invalid(format!("list {path}: {e}")))?;
        let mut n = 0;
        while let Ok(Some(entry)) = rd.next_entry().await {
            if n >= LIST_CAP {
                break;
            }
            n += 1;
            let name = entry.file_name().to_string_lossy().to_string();
            let kind = match entry.file_type().await {
                Ok(ft) if ft.is_dir() => "dir ",
                Ok(_) => "file",
                Err(_) => "unk ",
            };
            let size = entry.metadata().await.map(|m| m.len()).unwrap_or(0);
            lines.push(format!("{kind} {size:>10} {name}"));
        }
    }
    if lines.is_empty() {
        lines.push(format!("{path} is empty"));
    } else {
        lines.push(format!("[{} entries shown]", lines.len()));
    }
    Ok(lines.join("\n"))
}

/// Convert a glob pattern to an anchored regex: `**` crosses `/`, `*` and `?` do not.
fn glob_to_regex(pattern: &str) -> Result<regex::Regex> {
    let mut re = String::from("^");
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                if chars.peek() == Some(&'*') {
                    chars.next();
                    if chars.peek() == Some(&'/') {
                        // `**/` spans zero or more directories.
                        chars.next();
                        re.push_str("(?:.*/)?");
                    } else {
                        re.push_str(".*");
                    }
                } else {
                    re.push_str("[^/]*");
                }
            }
            '?' => re.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(c);
            }
            _ => re.push(c),
        }
    }
    re.push('$');
    regex::Regex::new(&re).map_err(|e| Error::Invalid(format!("glob {pattern}: {e}")))
}

async fn glob_files(cwd: &Path, pattern: &str, path: &str) -> Result<String> {
    let re = glob_to_regex(pattern)?;
    let root = resolve(cwd, path);
    let root = root.as_path();
    let mut hits: Vec<String> = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_map(|e| e.ok())
        .take(LIST_CAP)
    {
        // Match the pattern against the path relative to the search root, so
        // `src/*.rs` finds `<root>/src/main.rs` the way a shell would.
        let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        if re.is_match(&rel.to_string_lossy()) {
            hits.push(entry.path().to_string_lossy().into_owned());
        }
    }
    if hits.is_empty() {
        hits.push(format!("no matches for {pattern} under {path}"));
    } else {
        hits.push(format!("[{} matches]", hits.len()));
    }
    Ok(hits.join("\n"))
}

async fn grep(cwd: &Path, pattern: &str, path: &str, glob: Option<&str>) -> Result<String> {
    if pattern.is_empty() {
        return Err(Error::Invalid("grep needs a pattern".into()));
    }
    let re = regex::Regex::new(pattern)
        .map_err(|e| Error::Invalid(format!("grep pattern: {e}")))?;
    let glob_re = match glob {
        Some(g) => Some(glob_to_regex(g)?),
        None => None,
    };
    let mut hits: Vec<String> = Vec::new();
    let root = resolve(cwd, path);
    for entry in walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let s = entry.path().to_string_lossy();
        if let Some(g) = &glob_re {
            // Same rule as `glob`: the filter sees the path relative to the search root.
            let rel = entry.path().strip_prefix(&root).unwrap_or(entry.path());
            if !g.is_match(&rel.to_string_lossy()) {
                continue;
            }
        }
        let Ok(bytes) = tokio::fs::read(entry.path()).await else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                hits.push(format!("{}:{}:{}", s, i + 1, line.trim()));
                if hits.len() >= GREP_CAP {
                    break;
                }
            }
        }
        if hits.len() >= GREP_CAP {
            break;
        }
    }
    if hits.is_empty() {
        hits.push(format!("no matches for /{pattern}/ under {path}"));
    } else {
        hits.push(format!("[{} matches shown]", hits.len()));
    }
    Ok(hits.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shell_runs_and_reports_exit() {
        let out = shell("echo hello | tr a-z A-Z", Path::new("")).await.unwrap();
        assert_eq!(out.trim(), "HELLO");
        let bad = shell("exit 3", Path::new("")).await.unwrap();
        assert!(bad.contains("[exit code: 3]"));
    }

    #[tokio::test]
    async fn shell_runs_in_the_given_folder() {
        let dir = std::env::temp_dir().join("builtin-cwd-shell-test");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let out = shell("pwd", &dir).await.unwrap();
        assert_eq!(out.trim(), dir.canonicalize().unwrap().to_str().unwrap());
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn file_tools_resolve_relative_paths_against_the_folder() {
        let dir = std::env::temp_dir().join("builtin-cwd-files-test");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        BuiltinTool::WriteFile
            .run(r#"{"path":"site/index.html","content":"<h1>hi</h1>"}"#, &dir)
            .await
            .unwrap();
        assert!(dir.join("site/index.html").is_file());

        let read = BuiltinTool::ReadFile
            .run(r#"{"path":"site/index.html"}"#, &dir)
            .await
            .unwrap();
        assert!(read.contains("<h1>hi</h1>"), "{read}");

        // Absolute paths still win over the folder.
        let abs = dir.join("site/index.html");
        let read_abs = BuiltinTool::ReadFile
            .run(&format!(r#"{{"path":"{}"}}"#, abs.display()), Path::new("/nonexistent"))
            .await
            .unwrap();
        assert!(read_abs.contains("<h1>hi</h1>"), "{read_abs}");

        // An empty path must still be rejected, not silently become the folder.
        let err = BuiltinTool::WriteFile.run(r#"{"content":"x"}"#, &dir).await;
        assert!(err.is_err());
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn shell_sees_no_parent_secrets() {
        let _lock = crate::env_lock::guard();
        std::env::set_var("AURA_FAKE_SECRET", "sk-nope");
        let out = shell("env", Path::new("")).await.unwrap();
        assert!(!out.contains("AURA_FAKE_SECRET"), "leaked:\n{out}");
        std::env::remove_var("AURA_FAKE_SECRET");
    }

    #[tokio::test]
    async fn read_write_edit_roundtrip() {
        let dir = std::env::temp_dir().join("builtin-tools-test");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let file = dir.join("a.txt");

        write_file(Path::new(""), file.to_str().unwrap(), "one\ntwo\nthree\n").await.unwrap();
        let out = read_file(Path::new(""), file.to_str().unwrap(), 0, 2).await.unwrap();
        assert!(out.contains("one\ntwo"), "{out}");

        edit_file(Path::new(""), file.to_str().unwrap(), "two", "TWO", false).await.unwrap();
        let after = read_file(Path::new(""), file.to_str().unwrap(), 0, 10).await.unwrap();
        assert!(after.contains("TWO"), "{after}");

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn edit_reports_missing_old_string() {
        let dir = std::env::temp_dir().join("builtin-edit-test");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let file = dir.join("a.txt");
        write_file(Path::new(""), file.to_str().unwrap(), "alpha").await.unwrap();
        let err = edit_file(Path::new(""), file.to_str().unwrap(), "zzz", "y", false).await;
        assert!(err.is_err());
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn list_and_glob_and_grep_find_things() {
        let dir = std::env::temp_dir().join("builtin-list-test");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(dir.join("src")).await.unwrap();
        write_file(Path::new(""), dir.join("src/main.rs").to_str().unwrap(), "fn main() {}\n").await.unwrap();
        write_file(Path::new(""), dir.join("README.md").to_str().unwrap(), "# hi\n").await.unwrap();

        let listing = list_files(Path::new(""), dir.to_str().unwrap(), true).await.unwrap();
        assert!(listing.contains("main.rs") && listing.contains("README.md"), "{listing}");

        let g = glob_files(Path::new(""), "src/*.rs", dir.to_str().unwrap()).await.unwrap();
        assert!(g.contains("main.rs"), "{g}");

        let hits = grep(Path::new(""), "fn main", dir.to_str().unwrap(), None).await.unwrap();
        assert!(hits.contains("main.rs"), "{hits}");
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn search_tools_work_from_the_project_folder() {
        let dir = std::env::temp_dir().join(format!("builtin-cwd-search-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(dir.join("src")).await.unwrap();
        write_file(&dir, "src/main.rs", "fn main() {}\n").await.unwrap();

        // "." is the folder itself: no `/./` in what the model sees.
        let by_dot = grep(&dir, "fn main", ".", None).await.unwrap();
        assert!(by_dot.contains("main.rs") && !by_dot.contains("/./"), "{by_dot}");
        let globbed = glob_files(&dir, "src/*.rs", ".").await.unwrap();
        assert!(globbed.contains("main.rs") && !globbed.contains("/./"), "{globbed}");

        // The glob filter sees paths relative to the search root, as `glob` does.
        let in_src = grep(&dir, "fn main", "src", Some("*.rs")).await.unwrap();
        assert!(in_src.contains("main.rs"), "{in_src}");
        let from_top = grep(&dir, "fn main", ".", Some("src/*.rs")).await.unwrap();
        assert!(from_top.contains("main.rs"), "{from_top}");
        let other_ext = grep(&dir, "fn main", ".", Some("**/*.md")).await.unwrap();
        assert!(other_ext.contains("no matches"), "{other_ext}");
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[test]
    fn glob_semantics() {
        let re = glob_to_regex("src/**/*.rs").unwrap();
        assert!(re.is_match("src/a.rs"));
        assert!(re.is_match("src/deep/a.rs"));
        assert!(!re.is_match("src/a.md"));
        let re = glob_to_regex("*.toml").unwrap();
        assert!(re.is_match("Cargo.toml"));
        assert!(!re.is_match("src/Cargo.toml"));
    }

    #[test]
    fn every_builtin_has_name_schema_and_policy() {
        for tool in BuiltinTool::all() {
            let def = tool.def();
            assert!(!def.name.is_empty());
            assert_eq!(def.parameters["type"], "object");
            assert!(def.parameters["properties"].is_object());
            // Mutating tools must be gated; readers must not.
            match tool {
                BuiltinTool::Shell | BuiltinTool::WriteFile | BuiltinTool::EditFile => {
                    assert!(tool.needs_approval())
                }
                _ => assert!(!tool.needs_approval()),
            }
        }
    }

    #[tokio::test]
    async fn sandbox_target_blocks_escapes_and_respects_read_only_workspace() {
        use crate::targets::{ExecutionTargetKind, SandboxBackend};
        let dir = std::env::temp_dir().join(format!("aura-sandbox-builtin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ok.txt"), "hello sandbox").unwrap();

        let ro_sandbox = ExecutionTargetKind::LocalSandbox {
            backend: SandboxBackend::Auto,
            network: false,
            writable_cwd: false,
        };
        let inside = BuiltinTool::ReadFile
            .run_on_target(r#"{"path":"ok.txt"}"#, &dir, &ro_sandbox)
            .await
            .unwrap();
        assert!(inside.contains("hello sandbox"));

        let escape = BuiltinTool::ReadFile
            .run_on_target(r#"{"path":"../../etc/passwd"}"#, &dir, &ro_sandbox)
            .await;
        assert!(escape.is_err());

        let ro_write = BuiltinTool::WriteFile
            .run_on_target(r#"{"path":"new.txt","content":"nope"}"#, &dir, &ro_sandbox)
            .await;
        assert!(ro_write.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
