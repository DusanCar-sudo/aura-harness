//! Cross-agent reusable Skills loader, editor, chat-to-skill packager, and prompt injector.
//!
//! Reads standard `SKILL.md` skills across `~/.agents/skills`, `~/.aura/skills`,
//! `<project>/.agents/skills`, and `~/.hermes/skills` so workflows authored in
//! CLI, Desktop, or Hermes are all reusable in one place.

use crate::error::{Error, Result};
use crate::session::Session;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkillScope {
    Agents,
    Aura,
    Project,
    Hermes,
}

impl SkillScope {
    pub fn label(self) -> &'static str {
        match self {
            SkillScope::Agents => "Agents",
            SkillScope::Aura => "Aura",
            SkillScope::Project => "Project",
            SkillScope::Hermes => "Hermes",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub scope: SkillScope,
    pub path: PathBuf,
    pub body: String,
}

/// Primary cross-agent skill installation directory (`~/.agents/skills` or `$AURA_SKILLS_DIR`).
pub fn primary_skills_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AURA_SKILLS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".agents/skills")
}

/// Discover all `SKILL.md` skills across standard directories (deduplicated by skill id,
/// highest-priority root wins: Project > Aura > Agents > Hermes).
pub fn discover_skills(project_root: Option<&Path>) -> Vec<SkillEntry> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    let mut roots: Vec<(SkillScope, PathBuf)> = Vec::new();
    if let Some(proj) = project_root {
        let p = proj.join(".agents/skills");
        if p.is_dir() {
            roots.push((SkillScope::Project, p));
        }
    }
    if let Ok(override_dir) = std::env::var("AURA_SKILLS_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            roots.push((SkillScope::Agents, PathBuf::from(trimmed)));
            return discover_from_roots(&roots);
        }
    }
    roots.push((SkillScope::Aura, crate::config::aura_home().join("skills")));
    roots.push((SkillScope::Agents, home.join(".agents/skills")));
    roots.push((SkillScope::Hermes, home.join(".hermes/skills")));
    discover_from_roots(&roots)
}

/// Discover `SKILL.md` files from explicit `(scope, dir)` roots (used by tests and `discover_skills`).
pub fn discover_from_roots(roots: &[(SkillScope, PathBuf)]) -> Vec<SkillEntry> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (scope, root) in roots {
        if !root.is_dir() {
            continue;
        }
        collect_dir(*scope, root, 0, &mut seen, &mut out);
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

fn collect_dir(
    scope: SkillScope,
    dir: &Path,
    depth: usize,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<SkillEntry>,
) {
    if depth > 2 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if fname.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let skill_md = path.join("SKILL.md");
            if skill_md.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&skill_md) {
                    let parsed = parse_skill_md(fname, scope, &skill_md, &raw);
                    if seen.insert(parsed.id.clone()) {
                        out.push(parsed);
                    }
                }
            } else {
                collect_dir(scope, &path, depth + 1, seen, out);
            }
        }
    }
}

/// Parse a `SKILL.md` file with YAML frontmatter (`name`, `description`).
pub fn parse_skill_md(dir_name: &str, scope: SkillScope, path: &Path, raw: &str) -> SkillEntry {
    let mut name = dir_name.to_string();
    let mut description = String::new();
    let mut body = raw.to_string();

    if let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) {
        if let Some(end_idx) = rest.find("\n---") {
            let fm = &rest[..end_idx];
            let after = &rest[end_idx + 4..];
            body = after.trim_start_matches(['\r', '\n']).to_string();
            for line in fm.lines() {
                let trimmed = line.trim();
                if let Some((k, v)) = trimmed.split_once(':') {
                    let val = unquote(v.trim());
                    match k.trim() {
                        "name" if !val.is_empty() => name = val,
                        "description" => description = val,
                        _ => {}
                    }
                }
            }
        }
    }

    let id = slugify(&name);
    SkillEntry {
        id,
        name,
        description,
        scope,
        path: path.to_path_buf(),
        body,
    }
}

/// Write a reusable `SKILL.md` into `skills_root/<slug>/SKILL.md` (creating parent dirs).
pub fn save_skill(
    skills_root: &Path,
    name: &str,
    description: &str,
    body: &str,
) -> Result<SkillEntry> {
    let slug = slugify(name);
    if slug.is_empty() {
        return Err(Error::Invalid("skill name cannot be empty".into()));
    }
    if let Some(kind) = crate::memory::detect_secret(body)
        .or_else(|| crate::memory::detect_secret(description))
    {
        return Err(Error::Invalid(format!(
            "refused to save secret ({kind}) into SKILL.md"
        )));
    }
    let dir = skills_root.join(&slug);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("SKILL.md");
    let esc = |s: &str| format!("\"{}\"", s.trim().replace('\n', " ").replace('"', "\\\""));
    let rendered = format!(
        "---\nname: {}\ndescription: {}\n---\n\n{}\n",
        slug,
        esc(description),
        body.trim_end(),
    );
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, rendered)?;
    std::fs::rename(&tmp, &path)?;
    Ok(SkillEntry {
        id: slug.clone(),
        name: slug,
        description: description.trim().to_string(),
        scope: SkillScope::Agents,
        path,
        body: body.trim_end().to_string(),
    })
}

/// Package a conversation into a reusable starter `SKILL.md` draft (name, description, body).
pub fn draft_skill_from_session(session: &Session) -> (String, String, String) {
    let raw_title = session.title().trim();
    let title = if raw_title.is_empty() || raw_title == "New chat" {
        "custom-workflow"
    } else {
        raw_title
    };
    let name = slugify(title);
    let description = format!("Reusable workflow packaged from conversation \"{title}\".");

    let mut body = format!("# {title}\n\n## When to Use\nUse this skill when handling tasks similar to \"{title}\".\n\n## Workflow Instructions\n");
    let mut step_num = 1usize;
    for msg in &session.messages {
        if msg.role == "user" && !msg.content.trim().is_empty() {
            let first = msg
                .content
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            let clipped: String = first.chars().take(180).collect();
            body.push_str(&format!("{step_num}. User intent: {clipped}\n"));
            step_num += 1;
            if step_num > 8 {
                break;
            }
        }
    }
    if let Some(last_ans) = session
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
    {
        body.push_str("\n## Verified Pattern / Reference Output\n");
        let excerpt: String = last_ans.content.trim().chars().take(1200).collect();
        body.push_str(&excerpt);
        body.push('\n');
    }
    (name, description, body)
}

/// Format active pinned skills + compact available-skills list for system-prompt injection.
pub fn render_skills_prompt(
    skills: &[SkillEntry],
    pinned_ids: &[String],
    disabled_ids: &[String],
    task: &str,
) -> String {
    let disabled: BTreeSet<&str> = disabled_ids.iter().map(String::as_str).collect();
    let pinned: BTreeSet<&str> = pinned_ids.iter().map(String::as_str).collect();
    let mut out = String::new();

    // Full bodies of pinned skills first.
    let mut pinned_blocks = Vec::new();
    for s in skills {
        if pinned.contains(s.id.as_str()) && !disabled.contains(s.id.as_str()) {
            let trimmed: String = s.body.trim().chars().take(4000).collect();
            pinned_blocks.push(format!("### Skill: {}\n{}", s.name, trimmed));
        }
    }
    if !pinned_blocks.is_empty() {
        out.push_str("## Pinned Active Skills\n");
        out.push_str(&pinned_blocks.join("\n\n"));
        out.push_str("\n\n");
    }

    let words = skill_words(task);
    let mut available: Vec<_> = skills.iter()
        .filter(|s| !disabled.contains(s.id.as_str()) && !pinned.contains(s.id.as_str()))
        .map(|s| {
            let name = skill_words(&s.name);
            let description = skill_words(&s.description);
            let name_matches = words.intersection(&name).count();
            let description_matches = words.intersection(&description).count();
            (s, name_matches * 4 + description_matches, name_matches >= 2 || name_matches == 1 && description_matches >= 2)
        }).collect();
    available.sort_by_key(|(_, score, _)| std::cmp::Reverse(*score));

    let automatic: Vec<_> = available.iter().filter(|(_, _, matched)| *matched).take(3)
        .map(|(s, _, _)| *s).collect();
    if !automatic.is_empty() {
        out.push_str("## Relevant Auto Skills\n");
        for s in &automatic {
            let body: String = s.body.trim().chars().take(2000).collect();
            out.push_str(&format!("### Skill: {} ({})\n{}\n\n", s.name, s.path.display(), body));
        }
    }

    let avail: Vec<String> = available.into_iter()
        .filter(|(s, _, _)| !automatic.contains(s)).take(40)
        .map(|(s, _, _)| {
            let desc: String = s.description.chars().take(110).collect();
            format!("- {} ({}): {}", s.name, s.path.display(), desc)
        })
        .collect();
    if !avail.is_empty() {
        out.push_str("## Available Local Skills (read SKILL.md via read_file when relevant)\n");
        out.push_str(&avail.join("\n"));
    }

    out.trim().to_string()
}

fn skill_words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| word.len() >= 4 || word.eq_ignore_ascii_case("3d") || word.eq_ignore_ascii_case("qa"))
        .map(str::to_ascii_lowercase)
        .filter(|word| !matches!(word.as_str(), "aura" | "aurora" | "with" | "this" | "that" | "from" | "when" | "your" | "into" | "using" | "then" | "have" | "need" | "make" | "want" | "will" | "should"))
        .collect()
}

pub fn slugify(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    slug.trim_matches('-').chars().take(48).collect()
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
    use crate::api::Message;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-skills-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn auto_skills_use_the_current_task_beyond_the_catalog_limit() {
        let mut skills: Vec<_> = (0..45).map(|i| {
            let name = format!("filler-{i}");
            parse_skill_md(&name, SkillScope::Aura, Path::new("SKILL.md"), "unrelated")
        }).collect();
        skills.push(parse_skill_md("godot-game-playtest", SkillScope::Aura, Path::new("SKILL.md"),
            "---\nname: godot-game-playtest\ndescription: Test a 3D Godot game by running a gameplay smoke test\n---\nAssert the checkpoint."));

        let prompt = render_skills_prompt(&skills, &[], &[], "Playtest this Godot game");
        assert!(prompt.contains("## Relevant Auto Skills"));
        assert!(prompt.contains("Assert the checkpoint."));
        let prompt = render_skills_prompt(&skills, &[], &["godot-game-playtest".into()], "Playtest Godot");
        assert!(!prompt.contains("godot-game-playtest"));
    }

    #[test]
    fn saves_discovers_deduplicates_and_injects_pinned_skills() {
        let agents = temp_dir();
        let hermes = temp_dir();
        save_skill(&agents, "Release Check", "Verify tests before shipping", "# Steps\n1. Run tests").unwrap();
        save_skill(&hermes, "Release Check", "Older hermes copy", "# Old").unwrap();
        save_skill(&hermes, "Hermes Watch", "Monitor discord", "# Watch").unwrap();

        let found = discover_from_roots(&[
            (SkillScope::Agents, agents.clone()),
            (SkillScope::Hermes, hermes.clone()),
        ]);
        assert_eq!(found.len(), 2);
        let rel = found.iter().find(|s| s.id == "release-check").unwrap();
        assert_eq!(rel.scope, SkillScope::Agents, "Agents root must win over Hermes duplicate");
        let hw = found.iter().find(|s| s.id == "hermes-watch").unwrap();
        assert_eq!(hw.scope, SkillScope::Hermes);

        let injected = render_skills_prompt(&found, &["release-check".into()], &[], "");
        assert!(injected.contains("## Pinned Active Skills"));
        assert!(injected.contains("1. Run tests"));
        assert!(injected.contains("hermes-watch"));

        std::fs::remove_dir_all(agents).unwrap();
        std::fs::remove_dir_all(hermes).unwrap();
    }

    #[test]
    fn packages_session_into_reusable_skill_draft() {
        let mut s = Session::new("Deploy Vercel App");
        s.messages.push(Message::user("Run build and deploy to Vercel prod"));
        let mut ans = Message::user("");
        ans.role = "assistant".into();
        ans.content = "Ran npm run build and npx vercel --prod --yes.".into();
        s.messages.push(ans);

        let (name, desc, body) = draft_skill_from_session(&s);
        assert_eq!(name, "deploy-vercel-app");
        assert!(desc.contains("Deploy Vercel App"));
        assert!(body.contains("npx vercel --prod --yes"));
    }
}
