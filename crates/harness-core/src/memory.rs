//! Unlimited plain-file shared memory (AGENTMEM / Mnemai) + `AURA.md` standing rules.
//!
//! Unlike SQLite-backed or character-capped desktop memory stores, every note is a
//! plain UTF-8 Markdown file with YAML frontmatter in `/mnt/agentmem/shared` (or
//! `$MNEMAI_STORE` / `~/.mnemai/store`), indexed by `MEMORY.md`. Safe across Linux,
//! Windows, exFAT, and Tailscale sync with zero character caps.

use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

/// One memory note in the plain-file AGENTMEM / Mnemai store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryNote {
    /// File stem + `.md` (e.g. `aura-harness-project.md`).
    pub filename: String,
    pub name: String,
    pub description: String,
    /// `user | feedback | project | reference | reasoning | understanding`
    pub note_type: String,
    /// `observed | instructed | inferred | remembered | hypothesis`
    pub source: String,
    pub verified: bool,
    pub modified: String,
    pub body: String,
    pub path: PathBuf,
}

impl MemoryNote {
    pub fn char_count(&self) -> usize {
        self.body.chars().count()
    }

    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }
}

/// Resolve the shared memory directory:
/// 1. `$MNEMAI_STORE` (explicit override, also used by tests & QA)
/// 2. `/mnt/agentmem/shared` (canonical Linux AGENTMEM partition)
/// 3. `~/.mnemai/store` (standalone fallback)
pub fn store_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MNEMAI_STORE") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let agentmem = PathBuf::from("/mnt/agentmem/shared");
    if agentmem.is_dir() {
        return agentmem;
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".mnemai/store")
}

/// Canonical standing rules file (`~/AURA.md`, or `$AURA_MD_PATH` for isolated tests).
pub fn aura_md_path() -> PathBuf {
    if let Ok(p) = std::env::var("AURA_MD_PATH") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("AURA.md")
}

/// Load `~/AURA.md` (returns empty string if absent).
pub fn load_aura_md() -> String {
    std::fs::read_to_string(aura_md_path()).unwrap_or_default()
}

/// Save `~/AURA.md` atomically, refusing obvious secret tokens.
pub fn save_aura_md(content: &str) -> Result<()> {
    if let Some(kind) = detect_secret(content) {
        return Err(Error::Invalid(format!(
            "refused to save secret ({kind}) into AURA.md"
        )));
    }
    let path = aura_md_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Detect credential-shaped strings so secrets are never written into shared memory.
pub fn detect_secret(text: &str) -> Option<&'static str> {
    let patterns: [(&str, &str); 9] = [
        ("-----BEGIN PRIVATE KEY-----", "private key"),
        ("-----BEGIN RSA PRIVATE KEY-----", "RSA private key"),
        ("-----BEGIN OPENSSH PRIVATE KEY-----", "SSH private key"),
        ("sk-ant-", "Anthropic API key"),
        ("sk-proj-", "OpenAI API key"),
        ("sk-or-v1-", "OpenRouter API key"),
        ("ghp_", "GitHub personal access token"),
        ("github_pat_", "GitHub fine-grained token"),
        ("AIzaSy", "Google API key"),
    ];
    for (needle, label) in patterns {
        if text.contains(needle) {
            return Some(label);
        }
    }
    None
}

/// Normalize a note title/name into a safe kebab-case `.md` filename.
pub fn slugify_filename(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "untitled-note.md".to_string()
    } else if slug.ends_with(".md") {
        slug.to_string()
    } else {
        format!("{slug}.md")
    }
}

/// List all Markdown notes in `dir` (excluding `MEMORY.md`), sorted newest/name-first.
pub fn list_notes(dir: &Path) -> Result<Vec<MemoryNote>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.ends_with(".md") || fname.eq_ignore_ascii_case("MEMORY.md") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        out.push(parse_note(fname, &path, &raw));
    }
    out.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(out)
}

/// Filter notes by optional query (name, description, body, filename) and optional type filter.
pub fn filter_notes<'a>(
    notes: &'a [MemoryNote],
    query: &str,
    type_filter: Option<&str>,
) -> Vec<&'a MemoryNote> {
    let q = query.trim().to_ascii_lowercase();
    let tf = type_filter.map(|s| s.to_ascii_lowercase());
    notes
        .iter()
        .filter(|n| {
            if let Some(ref want) = tf {
                if !want.is_empty() && want != "all" && n.note_type.to_ascii_lowercase() != *want {
                    return false;
                }
            }
            if q.is_empty() {
                return true;
            }
            n.name.to_ascii_lowercase().contains(&q)
                || n.description.to_ascii_lowercase().contains(&q)
                || n.body.to_ascii_lowercase().contains(&q)
                || n.filename.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// Save a note to `dir/<filename>` atomically and upsert its pointer line in `MEMORY.md`.
pub fn save_note(dir: &Path, note: &MemoryNote) -> Result<MemoryNote> {
    if let Some(kind) = detect_secret(&note.body).or_else(|| detect_secret(&note.description)) {
        return Err(Error::Invalid(format!(
            "refused to store secret ({kind}) in shared memory"
        )));
    }
    std::fs::create_dir_all(dir)?;
    let filename = if note.filename.trim().is_empty() {
        slugify_filename(&note.name)
    } else if note.filename.ends_with(".md") {
        note.filename.trim().to_string()
    } else {
        format!("{}.md", note.filename.trim())
    };
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err(Error::Invalid("invalid memory filename".into()));
    }
    let mut saved = note.clone();
    saved.filename = filename.clone();
    saved.path = dir.join(&filename);
    saved.modified = chrono::Utc::now().to_rfc3339();
    if saved.name.trim().is_empty() {
        saved.name = filename.trim_end_matches(".md").to_string();
    }
    if saved.note_type.trim().is_empty() {
        saved.note_type = "project".to_string();
    }
    if saved.source.trim().is_empty() {
        saved.source = "observed".to_string();
    }

    let rendered = serialize_note(&saved);
    let tmp = saved.path.with_extension("md.tmp");
    std::fs::write(&tmp, rendered)?;
    std::fs::rename(&tmp, &saved.path)?;

    upsert_memory_index(dir, &saved)?;
    Ok(saved)
}

/// Delete a note from `dir` and remove its standalone line from `MEMORY.md` if present.
pub fn delete_note(dir: &Path, filename: &str) -> Result<()> {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err(Error::Invalid("invalid memory filename".into()));
    }
    let path = dir.join(filename);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    let index_path = dir.join("MEMORY.md");
    if let Ok(raw) = std::fs::read_to_string(&index_path) {
        let needle = format!("({filename})");
        let kept: Vec<&str> = raw
            .lines()
            .filter(|line| !line.contains(&needle))
            .collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        let tmp = index_path.with_extension("md.tmp");
        std::fs::write(&tmp, out)?;
        std::fs::rename(&tmp, &index_path)?;
    }
    Ok(())
}

fn upsert_memory_index(dir: &Path, note: &MemoryNote) -> Result<()> {
    let index_path = dir.join("MEMORY.md");
    let existing = std::fs::read_to_string(&index_path).unwrap_or_default();
    let needle = format!("({})", note.filename);
    let summary = if note.description.trim().is_empty() {
        note.name.trim().to_string()
    } else {
        note.description.trim().replace('\n', " ")
    };
    let pointer = format!("- [{}]({}) — {}", note.name.trim(), note.filename, summary);

    let mut replaced = false;
    let mut lines: Vec<String> = existing
        .lines()
        .map(|l| {
            if !replaced && l.contains(&needle) {
                replaced = true;
                pointer.clone()
            } else {
                l.to_string()
            }
        })
        .collect();
    if !replaced {
        lines.push(pointer);
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    let tmp = index_path.with_extension("md.tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(&tmp, &index_path)?;
    Ok(())
}

/// Parse YAML frontmatter + Markdown body without external YAML dependencies.
pub fn parse_note(filename: &str, path: &Path, raw: &str) -> MemoryNote {
    let mut name = filename.trim_end_matches(".md").to_string();
    let mut description = String::new();
    let mut note_type = "project".to_string();
    let mut source = "remembered".to_string();
    let mut verified = false;
    let mut modified = String::new();
    let mut body = raw.to_string();

    if let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) {
        if let Some(end_idx) = rest.find("\n---") {
            let fm = &rest[..end_idx];
            let after = &rest[end_idx + 4..];
            body = after.trim_start_matches(['\r', '\n']).to_string();
            for line in fm.lines() {
                let trimmed = line.trim();
                if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim();
                    let val = unquote(v.trim());
                    match key {
                        "name" if !val.is_empty() => name = val,
                        "description" => description = val,
                        "type" if !val.is_empty() => note_type = val,
                        "source" if !val.is_empty() => source = val,
                        "verified" => verified = val.eq_ignore_ascii_case("true"),
                        "modified" => modified = val,
                        _ => {}
                    }
                }
            }
        }
    }

    MemoryNote {
        filename: filename.to_string(),
        name,
        description,
        note_type,
        source,
        verified,
        modified,
        body,
        path: path.to_path_buf(),
    }
}

fn serialize_note(note: &MemoryNote) -> String {
    let esc = |s: &str| {
        let clean = s.replace('\n', " ").replace('"', "\\\"");
        format!("\"{clean}\"")
    };
    format!(
        "---\nname: {}\ndescription: {}\nmetadata:\n  node_type: memory\n  type: {}\n  source: {}\n  verified: {}\n  modified: {}\n---\n\n{}\n",
        esc(note.name.trim()),
        esc(note.description.trim()),
        note.note_type.trim(),
        note.source.trim(),
        if note.verified { "true" } else { "false" },
        note.modified.trim(),
        note.body.trim_end(),
    )
}

fn unquote(s: &str) -> String {
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s[1..s.len() - 1].replace("\\\"", "\"")
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-mem-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saves_lists_searches_updates_index_and_deletes_without_char_limits() {
        let dir = temp_store();
        let long_body = "Unlimited plain-file note content. ".repeat(500);
        let draft = MemoryNote {
            filename: String::new(),
            name: "Aura Harness Architecture".into(),
            description: "Plain-file memory beats character-capped stores".into(),
            note_type: "project".into(),
            source: "observed".into(),
            verified: true,
            modified: String::new(),
            body: long_body.clone(),
            path: PathBuf::new(),
        };
        let saved = save_note(&dir, &draft).unwrap();
        assert_eq!(saved.filename, "aura-harness-architecture.md");
        assert!(saved.char_count() > 15_000);

        let notes = list_notes(&dir).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].name, "Aura Harness Architecture");
        assert!(notes[0].verified);
        assert_eq!(notes[0].body.trim(), long_body.trim());

        let index = std::fs::read_to_string(dir.join("MEMORY.md")).unwrap();
        assert!(index.contains("(aura-harness-architecture.md)"));

        let hits = filter_notes(&notes, "character-capped", Some("project"));
        assert_eq!(hits.len(), 1);
        let miss = filter_notes(&notes, "character-capped", Some("user"));
        assert!(miss.is_empty());

        delete_note(&dir, &saved.filename).unwrap();
        assert!(list_notes(&dir).unwrap().is_empty());
        let index_after = std::fs::read_to_string(dir.join("MEMORY.md")).unwrap();
        assert!(!index_after.contains("aura-harness-architecture.md"));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_secret_tokens_in_memory_notes() {
        let dir = temp_store();
        let bad = MemoryNote {
            filename: "oops.md".into(),
            name: "Oops".into(),
            description: "leaked".into(),
            note_type: "reference".into(),
            source: "observed".into(),
            verified: false,
            modified: String::new(),
            body: "token = ghp_1234567890abcdef".into(),
            path: PathBuf::new(),
        };
        let err = save_note(&dir, &bad).unwrap_err().to_string();
        assert!(err.contains("refused to store secret"), "{err}");
        assert!(!dir.join("oops.md").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
