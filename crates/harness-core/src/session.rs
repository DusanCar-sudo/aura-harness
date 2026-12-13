//! Conversation model + JSONL persistence.
//!
//! One JSON line per message in `<data>/aura-harness/sessions/<uuid>.jsonl`.
//! Line 1 is a header line recording the session title.

use crate::api::Message;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionHeader {
    pub id: String,
    pub title: String,
    pub created: chrono::DateTime<chrono::Utc>,
    /// Isolated clean-room session: strips AURA.md, memory, and skills from prompts.
    #[serde(default)]
    pub blank_slate: bool,
    /// Optional workspace profile id active when this session was created.
    #[serde(default)]
    pub profile_id: String,
    /// Origin: empty / `"harness"` for native sessions, `"cli"` for imported Aura Code chats.
    #[serde(default)]
    pub source: String,
}

/// Lightweight summary of an `aura` CLI conversation stored in `~/.aura/sessions/*/*.json`.
#[derive(Debug, Clone)]
pub struct CliSessionHeader {
    pub id: String,
    pub title: String,
    pub created: chrono::DateTime<chrono::Utc>,
    pub project_label: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionLine {
    Header(SessionHeader),
    Message(Message),
}

#[derive(Debug, Clone)]
pub struct Session {
    pub header: SessionHeader,
    pub messages: Vec<Message>,
    path: PathBuf,
}

pub fn sessions_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AURA_HARNESS_HOME") {
        return PathBuf::from(dir).join("sessions");
    }
    let base = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            PathBuf::from(home).join(".local/share")
        });
    base.join("aura-harness/sessions")
}

impl Session {
    /// Create a brand-new in-memory session (not yet on disk).
    pub fn new(title: impl Into<String>) -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        Self {
            header: SessionHeader {
                id: id.clone(),
                title: title.into(),
                created: chrono::Utc::now(),
                blank_slate: false,
                profile_id: String::new(),
                source: "harness".to_string(),
            },
            messages: Vec::new(),
            path: sessions_dir().join(format!("{id}.jsonl")),
        }
    }

    /// Create a new Blank Slate (clean-room) session with zero memory/skills bleed.
    pub fn new_blank_slate(title: impl Into<String>) -> Self {
        let mut s = Self::new(title);
        s.header.blank_slate = true;
        s
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn title(&self) -> &str {
        &self.header.title
    }

    pub fn set_title(&mut self, title: impl Into<String>) -> std::io::Result<()> {
        self.header.title = title.into();
        self.save()
    }

    /// Load a session from its JSONL file.
    pub fn load(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        let mut header = None;
        let mut messages = Vec::new();
        for line in std::io::BufReader::new(file).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<SessionLine>(&line)? {
                SessionLine::Header(h) => header = Some(h),
                SessionLine::Message(m) => messages.push(m),
            }
        }
        let header = header
            .ok_or_else(|| Error::Invalid(format!("no header in {}", path.display())))?;
        Ok(Self {
            header,
            messages,
            path: path.to_path_buf(),
        })
    }

    /// List all sessions on disk, newest first by created timestamp.
    pub fn list_all() -> Result<Vec<SessionHeader>> {
        let dir = sessions_dir();
        let mut out = Vec::new();
        if !dir.exists() {
            return Ok(out);
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            // Fast path: header is the first line.
            let Ok(file) = std::fs::File::open(&path) else { continue };
            let Some(first) = std::io::BufReader::new(file).lines().next() else { continue };
            let Ok(first) = first else { continue };
            if let Ok(SessionLine::Header(h)) = serde_json::from_str::<SessionLine>(&first) {
                out.push(h);
            }
        }
        out.sort_by_key(|h| std::cmp::Reverse(h.created));
        Ok(out)
    }

    pub fn delete_on_disk(&self) -> std::io::Result<()> {
        std::fs::remove_file(&self.path)
    }

    /// Persist the whole session (atomic full rewrite; sessions stay small).
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("jsonl.tmp");
        {
            let file = std::fs::File::create(&tmp)?;
            let mut w = std::io::BufWriter::new(file);
            writeln!(
                w,
                "{}",
                serde_json::to_string(&SessionLine::Header(self.header.clone()))
                    .map_err(std::io::Error::other)?
            )?;
            for m in &self.messages {
                writeln!(
                    w,
                    "{}",
                    serde_json::to_string(&SessionLine::Message(m.clone()))
                        .map_err(std::io::Error::other)?
                )?;
            }
            w.flush()?;
        }
        std::fs::rename(&tmp, &self.path)
    }

    /// Import an `aura` CLI JSON session (`~/.aura/sessions/<proj>/<id>.json`) into a
    /// native Harness `Session` so it can be viewed and continued seamlessly in Desktop.
    pub fn import_cli_session(cli_path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(cli_path)?;
        let val: serde_json::Value = serde_json::from_str(&raw)?;
        let raw_id = val
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let id = format!("cli-{raw_id}");
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("CLI session")
            .to_string();
        let created = val
            .get("updatedAt")
            .or_else(|| val.get("createdAt"))
            .and_then(|v| v.as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(chrono::Utc::now);

        let mut messages = Vec::new();
        if let Some(history) = val.get("history").and_then(|v| v.as_array()) {
            for item in history {
                let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("");
                match role {
                    "user" => {
                        let content = item
                            .get("content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let mut m = Message::user(content);
                        m.ts = Some(created);
                        messages.push(m);
                    }
                    "assistant" => {
                        let content = item
                            .get("content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let reasoning = item
                            .get("reasoning")
                            .or_else(|| item.get("reasoning_content"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let mut calls = Vec::new();
                        if let Some(arr) = item.get("toolCalls").and_then(|v| v.as_array()) {
                            for (idx, tc) in arr.iter().enumerate() {
                                let cid = tc
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let name = tc
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("tool")
                                    .to_string();
                                let args = tc
                                    .get("input")
                                    .or_else(|| tc.get("arguments"))
                                    .map(|v| {
                                        if let Some(s) = v.as_str() {
                                            s.to_string()
                                        } else {
                                            v.to_string()
                                        }
                                    })
                                    .unwrap_or_else(|| "{}".to_string());
                                calls.push(crate::api::ToolCall::new(cid, idx, name, args));
                            }
                        }
                        messages.push(Message {
                            role: "assistant".into(),
                            content,
                            images: Vec::new(),
                            reasoning_content: reasoning,
                            tool_calls: calls,
                            tool_call_id: None,
                            ts: Some(created),
                        });
                    }
                    "tool_result" => {
                        if let Some(results) = item.get("results").and_then(|v| v.as_array()) {
                            for res in results {
                                let cid = res
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let out = res
                                    .get("content")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                messages.push(Message::tool_result(cid, out));
                            }
                        }
                    }
                    "tool" => {
                        let cid = item
                            .get("tool_call_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let out = item
                            .get("content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        messages.push(Message::tool_result(cid, out));
                    }
                    _ => {}
                }
            }
        }

        let path = sessions_dir().join(format!("{id}.jsonl"));
        Ok(Self {
            header: SessionHeader {
                id,
                title,
                created,
                blank_slate: false,
                profile_id: String::new(),
                source: "cli".to_string(),
            },
            messages,
            path,
        })
    }
}

/// Root directory where `aura` CLI stores its sessions (`~/.aura/sessions` or `$AURA_HOME/sessions`).
pub fn cli_sessions_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AURA_HOME") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("sessions");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".aura/sessions")
}

/// Scan recent `aura` CLI sessions (newest first, capped at `limit`).
pub fn list_cli_sessions(limit: usize) -> Vec<CliSessionHeader> {
    list_cli_sessions_in(&cli_sessions_dir(), limit)
}

pub fn list_cli_sessions_in(root: &Path, limit: usize) -> Vec<CliSessionHeader> {
    if !root.is_dir() {
        return Vec::new();
    }
    let mut files: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
    if let Ok(proj_dirs) = std::fs::read_dir(root) {
        for proj in proj_dirs.flatten() {
            let p_path = proj.path();
            if !p_path.is_dir() {
                continue;
            }
            let proj_label = p_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim_start_matches('_')
                .replace('_', "/");
            if let Ok(entries) = std::fs::read_dir(&p_path) {
                for entry in entries.flatten() {
                    let fpath = entry.path();
                    let Some(fname) = fpath.file_name().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if !fname.ends_with(".json") || fname.ends_with(".run.json") {
                        continue;
                    }
                    let mtime = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    files.push((mtime, proj_label.clone(), fpath));
                }
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.truncate(limit.max(1));

    let mut out = Vec::new();
    for (_mtime, proj_label, path) in files {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let Some(id) = val.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("CLI session")
            .to_string();
        let created = val
            .get("updatedAt")
            .or_else(|| val.get("createdAt"))
            .and_then(|v| v.as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(chrono::Utc::now);
        out.push(CliSessionHeader {
            id: id.to_string(),
            title,
            created,
            project_label: proj_label,
            path,
        });
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.created));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-harness-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_messages() {
        let _lock = crate::env_lock::guard();
        let dir = temp_home();
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        let mut s = Session::new("test");
        s.messages.push(Message::user("hello"));
        s.messages.push(Message {
            role: "assistant".into(),
            content: "answer".into(),
            images: Vec::new(),
            reasoning_content: "thought".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            ts: Some(chrono::Utc::now()),
        });
        s.save().unwrap();
        let loaded = Session::load(&s.path).unwrap();
        assert_eq!(loaded.title(), "test");
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].reasoning_content, "thought");
        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn list_all_sorts_newest_first() {
        let _lock = crate::env_lock::guard();
        let dir = temp_home();
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        let mut a = Session::new("old");
        a.header.created = chrono::Utc::now() - chrono::Duration::hours(2);
        a.save().unwrap();
        let mut b = Session::new("new");
        b.header.created = chrono::Utc::now();
        b.save().unwrap();
        let list = Session::list_all().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "new");
        assert_eq!(list[1].title, "old");
        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imports_aura_cli_session_json_with_tool_calls_and_results() {
        let _lock = crate::env_lock::guard();
        let dir = temp_home();
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        let cli_proj = dir.join("cli_sessions/_home_dusan");
        std::fs::create_dir_all(&cli_proj).unwrap();
        let sample = serde_json::json!({
            "id": "abc123",
            "title": "CLI refactor session",
            "createdAt": "2026-12-07T13:10:21.770Z",
            "updatedAt": "2026-12-07T13:15:00.000Z",
            "history": [
                {"role": "user", "content": "Check files"},
                {"role": "assistant", "content": "Checking.", "toolCalls": [{"id": "c1", "name": "list_dir", "input": {"path": "."}}]},
                {"role": "tool_result", "results": [{"id": "c1", "name": "list_dir", "content": "Cargo.toml"}]},
                {"role": "assistant", "content": "Found Cargo.toml."}
            ]
        });
        let cli_file = cli_proj.join("abc123.json");
        std::fs::write(&cli_file, sample.to_string()).unwrap();
        // Sidecar run file must be ignored by scanner.
        std::fs::write(cli_proj.join("abc123.run.json"), "{}").unwrap();

        let listed = list_cli_sessions_in(&dir.join("cli_sessions"), 10);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "abc123");
        assert_eq!(listed[0].title, "CLI refactor session");

        let imported = Session::import_cli_session(&cli_file).unwrap();
        assert_eq!(imported.header.source, "cli");
        assert_eq!(imported.messages.len(), 4);
        assert_eq!(imported.messages[1].tool_calls.len(), 1);
        assert_eq!(imported.messages[2].role, "tool");
        assert_eq!(imported.messages[2].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(imported.messages[3].content, "Found Cargo.toml.");

        let blank = Session::new_blank_slate("Isolated test");
        assert!(blank.header.blank_slate);

        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
