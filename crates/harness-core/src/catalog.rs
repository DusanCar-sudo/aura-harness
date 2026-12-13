//! Curated catalogue of MCP servers, skills, and workflows you can connect
//! to the harness. Each entry has a category + tags for semantic search:
//! typing "gaming" returns game-dev, 3D, and engine entries, typing
//! "social media" returns social Media MCPs, "3d game" returns 3D assets,
//! "summertime" returns the Summer Engine companion.
//!
//! Launch lines are unverified-at-runtime packages. Some need an API key or
//! path arg before they start — `needs_key` / `needs_args` flag those so the
//! browser can warn.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    pub name: &'static str,
    pub description: &'static str,
    pub launch_line: &'static str,
    /// Category for filter tabs in the UI: gaming, social, coding, etc.
    pub category: &'static str,
    /// Free-text tokens (lower-case) matched during search.
    pub tags: &'static str,
    /// Needs API key in environment.
    pub needs_key: bool,
    /// Needs a hand-supplied argument (path, connection string, …).
    pub needs_args: bool,
}

const fn entry(
    name: &'static str,
    description: &'static str,
    launch_line: &'static str,
    category: &'static str,
    tags: &'static str,
    needs_key: bool,
    needs_args: bool,
) -> CatalogEntry {
    CatalogEntry { name, description, launch_line, category, tags, needs_key, needs_args }
}

pub fn entries() -> &'static [CatalogEntry] {
    static ENTRIES: &[CatalogEntry] = &[
        // ── MCP servers (universal) ──────────────────────────────────────
        entry("memory", "Knowledge-graph memory read/write", "npx -y @modelcontextprotocol/server-memory", "core", "memory knowledge graph storage agent memory", false, false),
        entry("fetch", "Fetch a URL return clean text", "uvx mcp-server-fetch", "core", "http web fetch research", false, false),
        entry("sequential-thinking", "Step-by-step structured reasoning tool", "npx -y @modelcontextprotocol/server-sequential-thinking", "core", "reasoning think chain of thought planning", false, false),
        entry("time", "Current time and timezones", "/home/dusan/.local/bin/uvx mcp-server-time --local-timezone Asia/Ho_Chi_Minh", "core", "time date clock timezone", false, false),
        entry("everything", "Official reference MCP server exercising all features", "npx -y @modelcontextprotocol/server-everything", "core", "reference demo test", false, false),
        entry("filesystem", "Read and write files in workspace & home", "npx -y @modelcontextprotocol/server-filesystem /home/dusan /mnt/bigdata /mnt/agentmem", "core", "files directories io storage", false, false),
        entry("git", "Read and manipulate a git repo (append path)", "npx -y @modelcontextprotocol/server-git", "core", "git version control repo github", false, true),
        entry("puppeteer", "Drive headless browser: screenshots clicks navigation", "npx -y @modelcontextprotocol/server-puppeteer", "web", "browser screenshot scrape click navigation web automation", false, false),
        entry("playwright", "Fast headless browser automation: tabs click DOM screenshots", "npx --yes --prefer-offline @playwright/mcp@0.0.87 --headless --isolated", "web", "browser playwright chrome screenshot dom automation test", false, false),
        entry("aura-chrome", "Drive your logged-in Chrome tabs directly via extension bridge", "node /mnt/bigdata/aura-chrome/bridge/server.mjs", "web", "chrome browser aura extension tab screenshot click dom", false, false),
        entry("context7", "Up-to-date framework & library documentation lookup", "npx -y @upstash/context7-mcp", "coding", "docs documentation sdk api library context7 react rust", false, false),
        entry("exa", "Live semantic web search & deep extraction", "npx -y exa-mcp-server", "research", "exa search ai web research scrape semantic", true, false),
        entry("sqlite", "Query local SQLite databases via SQL", "/home/dusan/.local/bin/aura-sqlite-mcp --db-path /home/dusan/.aura/aura.db", "data", "sqlite sql db database local query", false, false),
        entry("brave-search", "Web search via Brave / Tavily / Exa / DDG", "/home/dusan/.local/bin/aura-brave-search-mcp", "research", "search web google bing brave research", false, false),
        entry("github", "GitHub issues PRs and code", "npx -y @modelcontextprotocol/server-github", "coding", "github version control issues pull requests code", true, false),
        entry("postgres", "Query a Postgres database", "npx -y @modelcontextprotocol/server-postgres", "data", "postgres sql database query data", false, true),
        entry("google-maps", "Places directions geocoding", "npx -y @modelcontextprotocol/server-google-maps", "data", "maps location geo places address", true, false),
        // ── All Aura-defined MCPs ────────────────────────────────────────
        entry("mnemai", "Aura shared memory layer", "/home/dusan/.local/bin/mnemai serve", "memory", "memory shared aura mnemai knowledge context agentmem", false, false),
        // ── Game development ─────────────────────────────────────────────
        entry("gamedev-catalog", "Curated MCP for game-dev workflows & CC0 Poly Haven assets", "/home/dusan/.local/bin/aura-gamedev-mcp", "gaming", "game gamedev 3d 2d unity godot unreal bevy phaser animation sprite texture scene", false, false),
        entry("unity-editor-mcp", "Unity Editor & project asset/script MCP bridge", "/home/dusan/.local/bin/unity mcp", "gaming", "unity 3d 2d csharp game editor scene prefab", false, false),
        entry("summer-engine", "Summer Engine editor and gameplay tools", "npx --yes --prefer-offline --package summer-engine@4.9.2 summer mcp", "gaming", "game 3d 2d scenes nodes script asset import export summer engine", false, false),
        entry("sketchfab", "Sketchfab 3D model search and download", "npx -y sketchfab-mcp", "gaming", "3d model asset sketchfab mesh texture game", true, false),
        // ── Social / communications ──────────────────────────────────────
        entry("twitter", "X/Twitter post and search", "npx -y twitter-mcp", "social", "social media twitter x post timeline tweet", true, true),
        entry("telegram", "Telegram bot messaging", "npx -y telegram-mcp", "social", "telegram messaging bot social chat", true, true),
        entry("slack", "Slack workspace integration", "npx -y slack-mcp", "social", "slack team chat messages channels", true, true),
        entry("discord", "Discord server integration", "npx -y discord-mcp", "social", "discord chat server messages guild", true, true),
        entry("reddit", "Reddit read and post", "npx -y reddit-mcp", "social", "reddit forum thread post social", true, false),
        entry("linkedin", "LinkedIn profile and connections", "npx -y linkedin-mcp", "social", "linkedin profile professional network", true, false),
        entry("instagram", "Instagram posts and insights", "npx -y instagram-mcp", "social", "instagram social photo post followers insights", true, false),
        // ── Productivity / office ────────────────────────────────────────
        entry("notion", "Notion pages databases and sync", "npx -y notion-mcp-server", "productivity", "notion notes documentation wiki database", true, false),
        entry("obsidian", "Obsidian vault read and write", "npx -y obsidian-mcp-server", "productivity", "obsidian notes markdown vault", false, true),
        entry("google-calendar", "Google Calendar events read create", "/home/dusan/.local/bin/aura-gcal-mcp", "productivity", "google calendar events schedule appointment meeting", false, false),
        entry("gmail", "Gmail IMAP/SMTP read draft and send", "/home/dusan/.local/bin/aura-gmail-mcp", "productivity", "gmail email mail send read messages inbox", false, false),
        entry("dropbox", "Dropbox file storage sync", "npx -y dropbox-mcp", "storage", "dropbox storage cloud files sync", true, false),
        entry("s3", "Manage Amazon S3 buckets and objects", "npx -y s3-mcp-server", "storage", "s3 aws bucket storage object upload download", true, true),
        // ── Coding / devtools ────────────────────────────────────────────
        entry("docker", "Docker container and image management", "npx -y docker-mcp", "coding", "docker container image devops build", false, false),
        entry("kubernetes", "Kubernetes cluster management", "npx -y kubernetes-mcp", "coding", "kubernetes k8s cluster pod deployment devops", false, true),
        entry("npm", "Search npm packages info", "npx -y npm-mcp", "coding", "npm node javascript package library", false, false),
        entry("pypi", "Search python packages", "npx -y pypi-mcp", "coding", "pypi python package library pip", false, false),
        entry("shell-commands", "Allow the model to run shell commands", "npx -y mcp-server-shell", "coding", "shell command terminal bash CLI execute", false, false),
        entry("wallet", "Ethereum wallet tools: balance transfer nft", "npx -y ethereum-mcp", "web3", "wallet ethereum nft transfer balance web3 crypto", true, true),
    ];
    ENTRIES
}

pub fn categories() -> &'static [&'static str] {
    &["core", "web", "memory", "coding", "research", "data", "gaming", "social", "productivity", "storage", "web3"]
}

/// Normalize text for matching — lowercase, split on non-alphanumeric, ASCII.
fn normalize(text: &str) -> String {
    text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect()
}

/// Tokenized, ranked keyword search (`len >= 2` tokens supported, e.g. "db",
/// "s3", "ai", "3d"). Empty query returns everything in catalog order.
pub fn search(query: &str) -> Vec<&'static CatalogEntry> {
    search_filtered(query, None)
}

/// Search catalog optionally constrained to one category tab.
pub fn search_filtered(query: &str, category: Option<&str>) -> Vec<&'static CatalogEntry> {
    let cat_filter = category.map(str::trim).filter(|c| !c.is_empty() && *c != "all");
    let pool: Vec<&'static CatalogEntry> = entries()
        .iter()
        .filter(|e| cat_filter.is_none_or(|c| e.category == c))
        .collect();

    let q = normalize(query);
    let q = q.trim();
    if q.is_empty() {
        return pool;
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    if tokens.iter().all(|t| t.len() < 2) {
        return Vec::new();
    }

    let mut scored: Vec<(i32, usize, &'static CatalogEntry)> = pool
        .into_iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let name_norm = normalize(e.name);
            let desc_norm = normalize(e.description);
            let cat_norm = normalize(e.category);
            let tags_norm = normalize(e.tags);
            let full = format!("{name_norm} {desc_norm} {cat_norm} {tags_norm}");

            let mut score = 0i32;
            if name_norm == q {
                score += 120;
            } else if name_norm.starts_with(q) {
                score += 70;
            } else if name_norm.contains(q) {
                score += 45;
            }
            if desc_norm.contains(q) || tags_norm.contains(q) {
                score += 25;
            }

            let mut token_hits = 0i32;
            for t in &tokens {
                if t.len() < 2 {
                    continue;
                }
                let expanded = map_alias(t);
                let hit_name = name_norm.contains(t) || name_norm.contains(expanded);
                let hit_elsewhere = full.contains(t) || full.contains(expanded);
                if hit_name {
                    score += 20;
                    token_hits += 1;
                } else if hit_elsewhere {
                    score += 8;
                    token_hits += 1;
                }
            }
            if score == 0 || token_hits == 0 {
                return None;
            }
            if !e.needs_key && !e.needs_args {
                score += 2;
            }
            Some((score, idx, e))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, e)| e).collect()
}

/// Map common user adjectives to their catalogue concept.
fn map_alias(tok: &str) -> &str {
    match tok {
        "gaming" | "games" | "game" => "game",
        "social" | "media" => "social",
        "3d" => "3d",
        "summertime" | "summer" => "summer",
        "assets" | "models" | "mesh" => "asset",
        "comms" | "communication" => "chat",
        "db" | "database" => "database",
        "web" => "web",
        "crypto" | "blockchain" | "nft" => "web3",
        "art" | "graphics" => "graphics",
        _ => tok,
    }
}

pub fn filter_by_category(category: &str) -> Vec<&'static CatalogEntry> {
    entries().iter().filter(|e| e.category == category).collect()
}

pub fn plugin_key(entry: &CatalogEntry) -> String {
    crate::config::normalize_name(entry.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entries_are_unique_and_complete() {
        let all = entries();
        assert!(!all.is_empty());
        assert!(all.len() >= 30, "catalog should have 30+ entries");
        for e in all {
            assert!(!e.name.is_empty());
            assert!(!e.description.is_empty());
            assert!(!e.launch_line.is_empty());
            assert!(!e.category.is_empty());
            assert!(!e.tags.is_empty());
            let argv = crate::config::split_args(e.launch_line);
            assert!(!argv.is_empty(), "{} has no argv", e.name);
        }
        let mut names: Vec<_> = all.iter().map(|e| e.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len(), "duplicate catalogue names");
    }

    #[test]
    fn semantic_search_matches_examples() {
        // Gaming returns game, summer, 3d entries
        let gaming = search("gaming");
        assert!(!gaming.is_empty());
        assert!(gaming.iter().any(|e| e.category == "gaming"), "gaming should return gaming category");

        // Social media returns social
        let social = search("social media");
        assert!(!social.is_empty());
        assert!(social.iter().any(|e| e.category == "social"));

        // 3D game — 3D game entries
        let three = search("3d game");
        assert!(!three.is_empty());

        // Summertime — summer engine
        let summer = search("summertime");
        assert!(summer.iter().any(|e| e.name.contains("summer")), "summertime should match summer-engine");

        // Workflows-related (storage/productivity)
        let work = search("cloud storage");
        assert!(!work.is_empty());

        // Empty query lists everything
        assert_eq!(search("").len(), entries().len());
        assert_eq!(search("   ").len(), entries().len());
        // Short 2-char queries work and rank cleanly
        assert!(search("s3").iter().any(|e| e.name == "s3"));
        assert!(search("db").iter().any(|e| e.category == "data"));
        assert!(search("chrome").iter().any(|e| e.name == "aura-chrome"));
        assert!(!search_filtered("memory", Some("memory")).is_empty());
        // No match
        assert!(search("zzz-nothing").is_empty());
    }

    #[test]
    fn category_filter_works() {
        let gaming = filter_by_category("gaming");
        assert!(!gaming.is_empty());
        for e in gaming { assert_eq!(e.category, "gaming"); }
    }

    #[test]
    fn plugin_keys_are_safe() {
        for e in entries() {
            let k = plugin_key(e);
            assert!(!k.is_empty());
            assert!(k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        }
    }
}