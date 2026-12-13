//! App config + credential storage.
//!
//! `~/.config/aura-harness/config.toml`  — model defaults, system prompt
//! `~/.config/aura-harness/credentials`  — `api_key=...`, mode 0600
//! `~/.config/aura-harness/plugins.toml` — MCP servers + local command tools

use crate::api::{Model, ReasoningEffort};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomProvider {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub plan: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub default_model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMemberConfig {
    pub id: String,
    pub name: String,
    pub brief: String,
    /// Empty string means follow the main composer model.
    #[serde(default)]
    pub model_id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_agents() -> Vec<AgentMemberConfig> {
    vec![
        AgentMemberConfig {
            id: "research-analyst".into(),
            name: "Research Analyst".into(),
            brief: "You are a research analyst. Establish the facts: what already exists, what the documentation says, and what is already solved. Be specific.".into(),
            model_id: String::new(),
            enabled: true,
        },
        AgentMemberConfig {
            id: "risk-analyst".into(),
            name: "Risk Analyst".into(),
            brief: "You are a risk analyst. Name what can go wrong: failure modes, security holes, data loss, edge cases, and the cost of being wrong.".into(),
            model_id: String::new(),
            enabled: true,
        },
        AgentMemberConfig {
            id: "critic-analyst".into(),
            name: "Critic Analyst".into(),
            brief: "You are a critic. Attack the obvious answer: what the task is missing, what it assumes that may be false, and what the simpler alternative is.".into(),
            model_id: String::new(),
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Optional model override (empty = keep current active model).
    #[serde(default)]
    pub model_id: String,
    /// Optional profile-specific prompt addendum layered onto base instructions.
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default = "default_true")]
    pub use_memory: bool,
    #[serde(default = "default_true")]
    pub use_skills: bool,
    #[serde(default = "default_true")]
    pub auto_approve: bool,
}

pub fn default_profiles() -> Vec<WorkspaceProfile> {
    vec![
        WorkspaceProfile {
            id: "default".into(),
            name: "Default".into(),
            description: "Full access with shared AGENTMEM memory and reusable skills.".into(),
            model_id: String::new(),
            system_prompt: String::new(),
            use_memory: true,
            use_skills: true,
            auto_approve: true,
        },
        WorkspaceProfile {
            id: "coding".into(),
            name: "Deep Coding".into(),
            description: "Strict verification, TDD-first edits, minimal chatter.".into(),
            model_id: String::new(),
            system_prompt: "Prioritize minimal surgical edits, run tests and compiler checks after every change, and verify outputs before claiming completion.".into(),
            use_memory: true,
            use_skills: true,
            auto_approve: true,
        },
        WorkspaceProfile {
            id: "research".into(),
            name: "Research".into(),
            description: "Source-backed synthesis with careful fact verification.".into(),
            model_id: String::new(),
            system_prompt: "Cite file paths, commands, or URLs for every concrete claim. Clearly distinguish observed facts from hypotheses.".into(),
            use_memory: true,
            use_skills: true,
            auto_approve: true,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub model: ModelChoice,
    /// Universal multi-provider selector: full model id (e.g. "claude-sonnet-4").
    #[serde(default)]
    pub model_id: String,
    /// Base URL auto-filled from the selected model's provider.
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub reasoning_effort: EffortChoice,
    #[serde(default)]
    pub theme: ThemeChoice,
    /// Optional full-app background image path.
    #[serde(default)]
    pub background_image: String,
    /// How much of the background image shows through the panels (0..=1).
    #[serde(default = "default_background_opacity")]
    pub background_opacity: f32,
    /// Which right-panel tab was open last: "files", "preview" or "plugins".
    #[serde(default)]
    pub right_panel_tab: String,
    /// The folder the file tree starts in, and therefore the project the
    /// Preview tab looks for a build in. Empty means the process CWD.
    #[serde(default)]
    pub project_root: String,
    /// List dotfiles and heavy folders in the file tree as well.
    #[serde(default)]
    pub show_hidden_files: bool,
    /// Full access: mutating tools (shell, write_file, edit_file, cmd_*)
    /// run without asking for approval first.
    #[serde(default = "default_true")]
    pub auto_approve: bool,
    #[serde(default)]
    pub system_prompt: String,
    /// Selected persona preset in Agent Setup ("agy", "tight", "research", "custom").
    #[serde(default)]
    pub agent_preset: String,
    /// Optional model override for the lead orchestrator agent (empty = follow main model).
    #[serde(default)]
    pub lead_model_id: String,
    /// Optional default model override for subagents (empty = follow main model).
    #[serde(default)]
    pub subagent_default_model_id: String,
    /// Configurable subagents for the Agents crew.
    #[serde(default = "default_agents")]
    pub agents: Vec<AgentMemberConfig>,
    /// User-added providers (Coding Plan / PAYG / Custom OpenAI-compatible).
    #[serde(default)]
    pub custom_providers: Vec<CustomProvider>,
    /// Voice used for text-to-speech. MiMo voices (mimo_default, Mia, …) are
    /// accepted by MiMo TTS; a long opaque id is treated as an ElevenLabs id.
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    /// Mirror session summaries to the shared AGENTMEM store (Aura memory layer).
    #[serde(default)]
    pub agentmem_mirror: bool,
    /// Whether the left conversations sidebar drawer is open (toggled with Ctrl+\).
    #[serde(default = "default_true")]
    pub sidebar_open: bool,
    /// Active workspace profile id (`default`, `coding`, `research`, or custom).
    #[serde(default = "default_profile_id")]
    pub active_profile: String,
    /// Saved workspace profiles (model, prompt overlay, memory/skills policy).
    #[serde(default = "default_profiles")]
    pub profiles: Vec<WorkspaceProfile>,
    /// Skill ids pinned for automatic full injection into normal chat turns.
    #[serde(default)]
    pub pinned_skills: Vec<String>,
    /// Skill ids excluded from system-prompt discovery.
    #[serde(default)]
    pub disabled_skills: Vec<String>,
    /// Active execution target id (`local-full`, `local-sandbox`, or custom SSH/aura-serve).
    #[serde(default = "crate::targets::default_target_id")]
    pub active_target: String,
    /// Saved execution targets (Local, Opt-in Sandbox, Remote SSH, Remote aura-serve).
    #[serde(default = "crate::targets::default_targets")]
    pub targets: Vec<crate::targets::ExecutionTargetProfile>,
    /// Active tool permission preset (FullAccess by default; ConfirmMutating & ReadOnly opt-in).
    #[serde(default)]
    pub permission_preset: crate::targets::PermissionPreset,
    /// Exact bytes of config.toml as we last loaded or wrote them. If the
    /// file on disk differs at save time, an external editor changed it
    /// underneath us; keep a backup instead of silently overwriting.
    #[serde(skip)]
    pub disk_bytes: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ModelChoice {
    #[default]
    #[serde(rename = "flash")]
    Flash,
    #[serde(rename = "v4pro")]
    V4Pro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EffortChoice {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "low")]
    Low,
    #[default]
    #[serde(rename = "high")]
    High,
    #[serde(rename = "max")]
    Max,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: ModelChoice::Flash,
            model_id: "deepseek-flash".to_string(),
            base_url: Some("https://api.deepseek.com/v1".to_string()),
            reasoning_effort: EffortChoice::High,
            theme: ThemeChoice::AuraCircle,
            background_image: String::new(),
            background_opacity: default_background_opacity(),
            right_panel_tab: "files".into(),
            project_root: "/mnt/onedata/projects".into(),
            show_hidden_files: false,
            auto_approve: default_true(),
            system_prompt: String::new(),
            agent_preset: String::new(),
            lead_model_id: String::new(),
            subagent_default_model_id: String::new(),
            agents: default_agents(),
            custom_providers: Vec::new(),
            tts_voice: default_tts_voice(),
            agentmem_mirror: true,
            sidebar_open: true,
            active_profile: default_profile_id(),
            profiles: default_profiles(),
            pinned_skills: Vec::new(),
            disabled_skills: Vec::new(),
            active_target: crate::targets::default_target_id(),
            targets: crate::targets::default_targets(),
            permission_preset: crate::targets::PermissionPreset::FullAccess,
            disk_bytes: String::new(),
        }
    }
}

impl Config {
    /// Active execution target profile (falls back to Local Host if missing).
    pub fn active_target_profile(&self) -> crate::targets::ExecutionTargetProfile {
        self.targets
            .iter()
            .find(|t| t.id == self.active_target)
            .cloned()
            .or_else(|| self.targets.first().cloned())
            .unwrap_or_else(|| crate::targets::default_targets().remove(0))
    }

    /// Effective permission preset, honoring legacy `auto_approve = false` configs.
    pub fn effective_permission(&self) -> crate::targets::PermissionPreset {
        match self.permission_preset {
            crate::targets::PermissionPreset::ReadOnly => {
                crate::targets::PermissionPreset::ReadOnly
            }
            crate::targets::PermissionPreset::ConfirmMutating => {
                crate::targets::PermissionPreset::ConfirmMutating
            }
            crate::targets::PermissionPreset::FullAccess => {
                if self.auto_approve {
                    crate::targets::PermissionPreset::FullAccess
                } else {
                    crate::targets::PermissionPreset::ConfirmMutating
                }
            }
        }
    }

    pub fn set_permission_preset(&mut self, preset: crate::targets::PermissionPreset) {
        self.permission_preset = preset;
        self.auto_approve = preset.auto_approve();
        // An explicit Full Access choice supersedes the old Game Dev profile default.
        if self.auto_approve {
            if let Some(profile) = self.profiles.iter_mut().find(|p| p.id == self.active_profile) {
                profile.auto_approve = true;
            }
        }
    }
}

fn default_profile_id() -> String {
    "default".to_string()
}

fn default_background_opacity() -> f32 {
    0.35
}

fn default_tts_voice() -> String {
    "mimo_default".to_string()
}

/// Which look to wear. The palettes themselves live in the app crate.
///
/// The first 10 entries are the canonical **Aura Circle Studio** worlds; the
/// remaining 9 are preserved legacy themes so existing `config.toml` files
/// keep loading cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    // ---- Aura Circle Studio (10 canonical worlds) ----
    #[default]
    #[serde(rename = "aura-circle")]
    AuraCircle,
    #[serde(rename = "nature", alias = "aura-nature")]
    Nature,
    #[serde(rename = "atelier-paper")]
    AtelierPaper,
    #[serde(rename = "copper-basalt")]
    CopperBasalt,
    #[serde(rename = "kyoto-vermilion")]
    KyotoVermilion,
    #[serde(rename = "saffron-indigo")]
    SaffronIndigo,
    #[serde(rename = "porcelain-cobalt")]
    PorcelainCobalt,
    #[serde(rename = "espresso-rose")]
    EspressoRose,
    #[serde(rename = "arctic-lime")]
    ArcticLime,
    #[serde(rename = "plum-amber")]
    PlumAmber,
    // ---- Classic / Legacy palettes (preserved for config.toml compatibility) ----
    #[serde(rename = "midnight")]
    Midnight,
    #[serde(rename = "chatgpt")]
    ChatGpt,
    #[serde(rename = "retro")]
    Retro,
    #[serde(rename = "paper")]
    Paper,
    #[serde(rename = "ember")]
    Ember,
    #[serde(rename = "ocean")]
    Ocean,
    #[serde(rename = "dracula")]
    Dracula,
    #[serde(rename = "solarized")]
    Solarized,
    #[serde(rename = "graphite")]
    Graphite,
}

impl ThemeChoice {
    /// The 10 canonical Aura Circle Studio themes (3 Classics + 7 Material Worlds).
    pub fn studio_themes() -> [ThemeChoice; 10] {
        [
            ThemeChoice::AuraCircle,
            ThemeChoice::Nature,
            ThemeChoice::AtelierPaper,
            ThemeChoice::CopperBasalt,
            ThemeChoice::KyotoVermilion,
            ThemeChoice::SaffronIndigo,
            ThemeChoice::PorcelainCobalt,
            ThemeChoice::EspressoRose,
            ThemeChoice::ArcticLime,
            ThemeChoice::PlumAmber,
        ]
    }

    /// The 9 preserved Classic / Legacy palettes.
    pub fn legacy_themes() -> [ThemeChoice; 9] {
        [
            ThemeChoice::Midnight,
            ThemeChoice::ChatGpt,
            ThemeChoice::Ember,
            ThemeChoice::Ocean,
            ThemeChoice::Dracula,
            ThemeChoice::Retro,
            ThemeChoice::Paper,
            ThemeChoice::Solarized,
            ThemeChoice::Graphite,
        ]
    }

    /// Every theme, Aura Studio first followed by Legacy.
    pub fn all() -> [ThemeChoice; 19] {
        [
            ThemeChoice::AuraCircle,
            ThemeChoice::Nature,
            ThemeChoice::AtelierPaper,
            ThemeChoice::CopperBasalt,
            ThemeChoice::KyotoVermilion,
            ThemeChoice::SaffronIndigo,
            ThemeChoice::PorcelainCobalt,
            ThemeChoice::EspressoRose,
            ThemeChoice::ArcticLime,
            ThemeChoice::PlumAmber,
            ThemeChoice::Midnight,
            ThemeChoice::ChatGpt,
            ThemeChoice::Ember,
            ThemeChoice::Ocean,
            ThemeChoice::Dracula,
            ThemeChoice::Retro,
            ThemeChoice::Paper,
            ThemeChoice::Solarized,
            ThemeChoice::Graphite,
        ]
    }

    /// True for the 10 canonical Aura Circle Studio themes.
    pub fn is_studio(self) -> bool {
        matches!(
            self,
            ThemeChoice::AuraCircle
                | ThemeChoice::Nature
                | ThemeChoice::AtelierPaper
                | ThemeChoice::CopperBasalt
                | ThemeChoice::KyotoVermilion
                | ThemeChoice::SaffronIndigo
                | ThemeChoice::PorcelainCobalt
                | ThemeChoice::EspressoRose
                | ThemeChoice::ArcticLime
                | ThemeChoice::PlumAmber
        )
    }

    /// Stable machine slug (matches serde name, CLI `/theme`, and `AURA_HARNESS_THEME`).
    pub fn slug(self) -> &'static str {
        match self {
            ThemeChoice::AuraCircle => "aura-circle",
            ThemeChoice::Nature => "nature",
            ThemeChoice::AtelierPaper => "atelier-paper",
            ThemeChoice::CopperBasalt => "copper-basalt",
            ThemeChoice::KyotoVermilion => "kyoto-vermilion",
            ThemeChoice::SaffronIndigo => "saffron-indigo",
            ThemeChoice::PorcelainCobalt => "porcelain-cobalt",
            ThemeChoice::EspressoRose => "espresso-rose",
            ThemeChoice::ArcticLime => "arctic-lime",
            ThemeChoice::PlumAmber => "plum-amber",
            ThemeChoice::Midnight => "midnight",
            ThemeChoice::ChatGpt => "chatgpt",
            ThemeChoice::Retro => "retro",
            ThemeChoice::Paper => "paper",
            ThemeChoice::Ember => "ember",
            ThemeChoice::Ocean => "ocean",
            ThemeChoice::Dracula => "dracula",
            ThemeChoice::Solarized => "solarized",
            ThemeChoice::Graphite => "graphite",
        }
    }

    /// Resolve a user-typed slug, label, or alias into a `ThemeChoice`.
    pub fn from_slug(raw: &str) -> Option<ThemeChoice> {
        let key = raw.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        match key.as_str() {
            "aura-circle" | "circle" | "obsidian" | "default" | "reset" => {
                Some(ThemeChoice::AuraCircle)
            }
            "nature" | "aura-nature" | "forest" => Some(ThemeChoice::Nature),
            "atelier-paper" | "atelier" | "vellum" => Some(ThemeChoice::AtelierPaper),
            "copper-basalt" | "copper" | "basalt" => Some(ThemeChoice::CopperBasalt),
            "kyoto-vermilion" | "kyoto" | "vermilion" => Some(ThemeChoice::KyotoVermilion),
            "saffron-indigo" | "saffron" | "indigo" => Some(ThemeChoice::SaffronIndigo),
            "porcelain-cobalt" | "porcelain" | "cobalt" => Some(ThemeChoice::PorcelainCobalt),
            "espresso-rose" | "espresso" | "rose" => Some(ThemeChoice::EspressoRose),
            "arctic-lime" | "arctic" | "lime" => Some(ThemeChoice::ArcticLime),
            "plum-amber" | "plum" | "amber" => Some(ThemeChoice::PlumAmber),
            "midnight" | "blueprint" | "matrix" => Some(ThemeChoice::Midnight),
            "chatgpt" | "gpt" | "openai" | "zinc" | "neutral" => Some(ThemeChoice::ChatGpt),
            "retro" => Some(ThemeChoice::Retro),
            "paper" | "cream" | "gruvbox" => Some(ThemeChoice::Paper),
            "ember" => Some(ThemeChoice::Ember),
            "ocean" | "cyan-grid" => Some(ThemeChoice::Ocean),
            "dracula" => Some(ThemeChoice::Dracula),
            "solarized" => Some(ThemeChoice::Solarized),
            "graphite" => Some(ThemeChoice::Graphite),
            _ => None,
        }
    }

    /// Label for the theme picker.
    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::AuraCircle => "Aura Circle",
            ThemeChoice::Nature => "Aura Nature",
            ThemeChoice::AtelierPaper => "Atelier Paper",
            ThemeChoice::CopperBasalt => "Copper Basalt",
            ThemeChoice::KyotoVermilion => "Kyoto Vermilion",
            ThemeChoice::SaffronIndigo => "Saffron Indigo",
            ThemeChoice::PorcelainCobalt => "Porcelain Cobalt",
            ThemeChoice::EspressoRose => "Espresso Rose",
            ThemeChoice::ArcticLime => "Arctic Lime",
            ThemeChoice::PlumAmber => "Plum Amber",
            ThemeChoice::Midnight => "Midnight",
            ThemeChoice::ChatGpt => "ChatGPT",
            ThemeChoice::Retro => "Retro",
            ThemeChoice::Paper => "Paper",
            ThemeChoice::Ember => "Ember",
            ThemeChoice::Ocean => "Ocean",
            ThemeChoice::Dracula => "Dracula",
            ThemeChoice::Solarized => "Solarized",
            ThemeChoice::Graphite => "Graphite",
        }
    }

    /// One-line tagline shown in the swatch grid and hover hints.
    pub fn hint(self) -> &'static str {
        match self {
            ThemeChoice::AuraCircle => "Obsidian · Warm Ivory",
            ThemeChoice::Nature => "Forest · Botanical Sage",
            ThemeChoice::AtelierPaper => "Light · Cotton Vellum",
            ThemeChoice::CopperBasalt => "Basalt · Burnished Copper",
            ThemeChoice::KyotoVermilion => "Lacquer · Matcha & Red",
            ThemeChoice::SaffronIndigo => "Indigo · Saffron & Ice",
            ThemeChoice::PorcelainCobalt => "Light · Klein Cobalt",
            ThemeChoice::EspressoRose => "Umber · Rose Gold",
            ThemeChoice::ArcticLime => "Titanium · Acid Lime",
            ThemeChoice::PlumAmber => "Aubergine · Honey Amber",
            ThemeChoice::Midnight => "Cool navy · Ice-blue accent",
            ThemeChoice::ChatGpt => "Neutral dark · Subtle emerald",
            ThemeChoice::Retro => "Near-black · Magenta accent",
            ThemeChoice::Paper => "Warm cream · Brass accent",
            ThemeChoice::Ember => "Charcoal · Ember-orange accent",
            ThemeChoice::Ocean => "Abyss teal · Aqua accent",
            ThemeChoice::Dracula => "Aubergine · Candy-pink accent",
            ThemeChoice::Solarized => "Solarized light · Blue accent",
            ThemeChoice::Graphite => "Neutral light · Steel accent",
        }
    }

    /// True for dark-surface themes; false for light-surface themes.
    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            ThemeChoice::AtelierPaper
                | ThemeChoice::PorcelainCobalt
                | ThemeChoice::Paper
                | ThemeChoice::Solarized
                | ThemeChoice::Graphite
        )
    }
}

impl From<ModelChoice> for Model {
    fn from(c: ModelChoice) -> Self {
        match c {
            ModelChoice::Flash => Model::Flash,
            ModelChoice::V4Pro => Model::V4Pro,
        }
    }
}

impl From<EffortChoice> for ReasoningEffort {
    fn from(c: EffortChoice) -> Self {
        match c {
            EffortChoice::None => ReasoningEffort::None,
            EffortChoice::Low => ReasoningEffort::Low,
            EffortChoice::High => ReasoningEffort::High,
            EffortChoice::Max => ReasoningEffort::Max,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpStartup {
    /// Boot at startup only if it is a lightweight core server (e.g. memory);
    /// otherwise keep in standby and boot automatically when work demands it.
    #[default]
    Auto,
    /// Always connect at startup.
    Always,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServer {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub startup: McpStartup,
}

impl McpServer {
    /// Whether this server should connect immediately at app startup.
    pub fn boots_at_startup(&self, name: &str) -> bool {
        if !self.enabled {
            return false;
        }
        match self.startup {
            McpStartup::Always => true,
            McpStartup::Auto => {
                let n = name.to_ascii_lowercase();
                n.contains("mnemai") || n == "memory" || n.ends_with("-memory")
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandTool {
    /// Program to execute. Args are an argv array — never a shell string.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub description: String,
    #[serde(default)]
    pub schema: toml::Table,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Plugins {
    #[serde(default)]
    pub mcp: std::collections::BTreeMap<String, McpServer>,
    #[serde(default)]
    pub cmd: std::collections::BTreeMap<String, CommandTool>,
}

fn default_true() -> bool {
    true
}

/// Universal Aura home directory — shared across all Aura tools (aura-code,
/// aura-harness, aura-dsh, etc.). Defaults to `~/.aura`, overridable via
/// `AURA_HOME`.
pub fn aura_home() -> PathBuf {
    if let Ok(dir) = std::env::var("AURA_HOME") {
        return PathBuf::from(dir);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".aura")
}

/// Harness-specific config dir — for persona, session storage, etc.
pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AURA_HARNESS_HOME") {
        return PathBuf::from(dir);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            PathBuf::from(home).join(".config")
        });
    base.join("aura-harness")
}

fn read_toml<T: for<'de> Deserialize<'de>>(path: &PathBuf) -> std::io::Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text)
            .map(Some)
            .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Config {
    pub fn load() -> std::io::Result<Self> {
        let path = config_dir().join("config.toml");
        let mut cfg: Self = read_toml(&path)?.unwrap_or_default();
        cfg.disk_bytes = std::fs::read_to_string(&path).unwrap_or_default();
        Ok(cfg)
    }

    /// Atomically write the config, never silently clobbering an external
    /// edit: if the file changed on disk since we last synced, the divergent
    /// copy is preserved as `config.toml.conflict.bak` (latest one wins).
    /// shortcut: external values are not merged back into memory — restart,
    /// or re-apply them from the .bak, to pick them up.
    pub fn save(&mut self) -> std::io::Result<()> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("config.toml");
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        if on_disk != self.disk_bytes && !on_disk.is_empty() {
            std::fs::write(dir.join("config.toml.conflict.bak"), &on_disk)?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| std::io::Error::other(e.to_string()))?;
        let tmp = dir.join(".config.toml.tmp");
        std::fs::write(&tmp, &text)?;
        std::fs::rename(&tmp, &path)?;
        self.disk_bytes = text;
        Ok(())
    }
}

impl Plugins {
    pub fn load() -> std::io::Result<Self> {
        Ok(read_toml(&config_dir().join("plugins.toml"))?.unwrap_or_default())
    }

    /// Write the config back, always keeping an explanatory header so the file
    /// still teaches you how to add a plugin by hand afterwards.
    pub fn save(&self) -> std::io::Result<()> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir)?;
        let body = toml::to_string_pretty(self).map_err(|e| std::io::Error::other(e.to_string()))?;
        std::fs::write(dir.join("plugins.toml"), format!("{PLUGINS_HEADER}{body}"))
    }
}

/// Rewritten above the tables every time plugins are saved.
const PLUGINS_HEADER: &str = "\
# Aura Harness plugins - MCP servers and local command tools.
#
#   [mcp.<name>]  the server's tools appear to the model as mcp_<name>_<tool>
#   [cmd.<name>]  appears as cmd_<name>; follows the active permission preset
#
# Add servers from Settings -> Plugins, or edit this file by hand.

";

pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Normalize a typed plugin name into a TOML-safe key.
pub fn normalize_name(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '-' || c == '_' || c == '.' || c.is_whitespace() {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "plugin".to_string()
    } else {
        trimmed
    }
}

/// Derive a plugin key from a launch line.
///
/// Wrapper programs (`npx`, `uvx`, `node`, …) name nothing themselves, so the
/// first non-flag argument after them is used instead:
/// `npx -y rea-agents mcp` → `rea_agents`, `/opt/bin/unity mcp` → `unity`.
pub fn derive_name(command_line: &str) -> String {
    const WRAPPERS: [&str; 9] = [
        "npx", "bunx", "uvx", "pnpm", "yarn", "npm", "node", "python", "python3",
    ];

    fn basename(token: &str) -> &str {
        token.rsplit('/').next().unwrap_or(token)
    }

    let tokens = split_args(command_line);
    let Some(first) = tokens.first() else {
        return "plugin".to_string();
    };

    let program = basename(first);
    if WRAPPERS.contains(&program) {
        if let Some(meaningful) = tokens.iter().skip(1).find(|t| !t.starts_with('-')) {
            return normalize_name(basename(meaningful));
        }
    }
    normalize_name(program)
}

/// Split typed arguments into argv; quotes group words.
pub fn split_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for c in raw.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            None => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Shape of Aura Code's `~/.aura/mcp.json`.
#[derive(serde::Deserialize)]
struct AuraMcpJson {
    #[serde(rename = "mcpServers", default)]
    servers: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct AuraMcpServer {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
}

/// MCP servers already declared for Aura Code, so they need not be retyped.
///
/// Empty (not an error) when the file is absent — the normal case on a machine
/// that never ran Aura Code.
pub fn aura_code_servers() -> Vec<(String, McpServer)> {
    read_aura_code_servers(&aura_home().join("mcp.json"))
}

/// Read the default shared MCP file under an explicit user home.
pub fn aura_code_servers_in(home: &Path) -> Vec<(String, McpServer)> {
    read_aura_code_servers(&home.join(".aura/mcp.json"))
}

fn read_aura_code_servers(path: &Path) -> Vec<(String, McpServer)> {
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<AuraMcpJson>(&text) else {
        return Vec::new();
    };
    parsed.servers.into_iter().filter_map(|(name, spec)| {
        let s = serde_json::from_value::<AuraMcpServer>(spec).ok()?;
        if validate_mcp_command(&s.command, &s.args).is_err() {
            return None;
        }
        Some((normalize_name(&name), McpServer {
            command: s.command,
            args: s.args,
            env: s.env,
            enabled: true,
            startup: Default::default(),
        }))
    }).collect()
}

/// Load all keys from the universal Aura .env file. Returns a map of
/// `KEY_NAME -> value` for every `KEY=value` line (ignoring comments/empty).
pub fn load_dotenv() -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let path = aura_home().join(".env");
    let Ok(text) = std::fs::read_to_string(path) else { return out; };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') { continue; }
        let Some((key, value)) = line.split_once('=') else { continue; };
        let key = key.trim();
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        if !key.is_empty() && !value.is_empty() {
            out.insert(key.to_string(), value);
        }
    }
    out
}

/// Aura Code's persistent key store (`~/.aura/keys.json`). This is the store
/// its provider picker writes to, so reading it makes the desktop harness and
/// the TUI share one set of keys. Values are never logged.
fn load_keys_json() -> std::collections::BTreeMap<String, String> {
    let path = aura_home().join("keys.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return std::collections::BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return std::collections::BTreeMap::new();
    };
    let mut out = std::collections::BTreeMap::new();
    if let Some(map) = value.as_object() {
        for (key, value) in map {
            if let Some(text) = value.as_str() {
                if !text.trim().is_empty() {
                    out.insert(key.clone(), text.trim().to_string());
                }
            }
        }
    }
    out
}

/// Universal API key lookup. Aura Code's `keys.json` wins over the inherited
/// environment (set `AURA_KEYS_ENV_WINS=1` to restore the old order), then
/// process env → Aura `.env` → legacy harness credentials.
/// The `key_name` argument can be any `*_API_KEY` or `DEEPSEEK_API_KEY`.
pub fn load_api_key_named(key_name: &str) -> Option<String> {
    let store = load_keys_json();
    let env_wins = std::env::var("AURA_KEYS_ENV_WINS").ok().as_deref() == Some("1");
    if !env_wins {
        if let Some(v) = store.get(key_name) {
            return Some(v.clone());
        }
    }
    if let Ok(v) = std::env::var(key_name) {
        if !v.trim().is_empty() { return Some(v.trim().to_string()); }
    }
    if let Some(v) = store.get(key_name) {
        return Some(v.clone());
    }
    if let Some(v) = load_dotenv().get(key_name) {
        if !v.trim().is_empty() { return Some(v.clone()); }
    }
    // Legacy path: ~/.config/aura-harness/credentials (uses api_key= prefix for DeepSeek only)
    let path = config_dir().join("credentials");
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            // Only fall back to bare `api_key=` for the historical DeepSeek key,
            // never for other providers or `*_BASE_URL` overrides.
            let legacy = if key_name == "DEEPSEEK_API_KEY" {
                line.strip_prefix("api_key=").map(|v| v.trim())
            } else {
                None
            };
            let named = line.strip_prefix(&format!("{}=", key_name)).map(|v| v.trim());
            for v in [legacy, named].into_iter().flatten() {
                if !v.is_empty() { return Some(v.to_string()); }
            }
        }
    }
    None
}

/// Backward-compatible alias for load_api_key_named("DEEPSEEK_API_KEY").
pub fn load_api_key() -> Option<String> {
    load_api_key_named("DEEPSEEK_API_KEY")
}

/// Reject obviously malformed API keys/tokens (e.g. pasted prose containing whitespace).
pub fn validate_key_value(key_name: &str, value: &str) -> std::result::Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let is_token_slot = key_name.ends_with("_API_KEY")
        || key_name.ends_with("_API_TOKEN")
        || key_name.ends_with("_TOKEN");
    if is_token_slot && trimmed.chars().any(char::is_whitespace) {
        return Err(format!(
            "{key_name} contains whitespace (looks like pasted text rather than a token)"
        ));
    }
    Ok(())
}

/// Atomically persist an env-style key or endpoint override into `~/.aura/keys.json`
/// with 0600 permissions. Passing an empty value removes that entry.
pub fn save_key_named(key_name: &str, value: &str) -> std::io::Result<()> {
    let key_name = key_name.trim();
    if key_name.is_empty() {
        return Ok(());
    }
    let trimmed = value.trim();
    if let Err(msg) = validate_key_value(key_name, trimmed) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg));
    }
    let dir = aura_home();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("keys.json");
    let mut map: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    if trimmed.is_empty() {
        map.remove(key_name);
    } else {
        map.insert(
            key_name.to_string(),
            serde_json::Value::String(trimmed.to_string()),
        );
    }

    let text = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let tmp = dir.join(".keys.json.tmp");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.flush()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, &text)?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Universal config.json loading from ~/.aura/config.json.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuraConfigJson {
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub effort: Option<EffortChoice>,
    #[serde(default)]
    pub theme: Option<ThemeChoice>,
    #[serde(default)]
    pub active_plugins: Vec<String>,
    #[serde(default)]
    pub fallbacks: Vec<String>,
}

pub fn load_config_json() -> AuraConfigJson {
    let path = aura_home().join("config.json");
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str(&text) {
            return parsed;
        }
    }
    AuraConfigJson::default()
}

pub fn save_config_json(cfg: &AuraConfigJson) -> std::io::Result<()> {
    let dir = aura_home();
    std::fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(dir.join("config.json"), text)
}

/// Store the API key with 0600 permissions.
pub fn store_api_key(key: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("credentials");
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)?;
    writeln!(f, "api_key={key}")?;
    f.flush()
}

/// Starter `plugins.toml`, written once so there is something to edit.
pub const PLUGINS_TEMPLATE: &str = r#"# Aura Harness plugins — MCP servers and local command tools.
#
# Everything declared here is offered to the model as a callable tool:
#   [mcp.<name>]  ->  tools appear as mcp_<name>_<tool>
#   [cmd.<name>]  ->  appears as cmd_<name>, and uses the active permission preset
#
# After editing, use Settings -> Reconnect (or restart the app).

# --- MCP servers (stdio) ---------------------------------------------------
# Any MCP server works: give the command that launches it and its args.
#
# The Aura memory layer (shared across agents) is added automatically when
# its server file exists. To pin it explicitly, uncomment:
#
# [mcp.mnemai]
# command = "node"
# args = ["/mnt/bigdata/aura-mnemai/mcp-server.mjs"]
# enabled = true
#
# REA (https://github.com/morluto/rea) is an MCP server for reverse
# engineering. Install it once with `npx rea-agents setup`, then declare the
# command that setup registers so this app can call it:
#
# [mcp.rea]
# command = "<command printed by rea-agents setup>"
# args = ["<args from that setup>"]
# enabled = false

# --- Local command tools ---------------------------------------------------
# `command` is a program; `args` is an argv list — never a shell string.
# `{{key}}` placeholders are filled from the model's JSON arguments.
#
# [cmd.today]
# command = "date"
# args = ["+%Y-%m-%d"]
# description = "Return today's date"
# enabled = true
"#;

/// Create `~/.config/aura-harness/` with a starter config and plugins file.
///
/// Existing files are never touched.
pub fn ensure_templates() -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    let plugins_path = dir.join("plugins.toml");
    if !plugins_path.exists() {
        std::fs::write(&plugins_path, PLUGINS_TEMPLATE)?;
    }
    if !dir.join("config.toml").exists() {
        let mut fresh = Config::default();
        fresh.save()?;
    }
    Ok(())
}

/// Best-effort default plugin set: the Aura Mnemai memory server when present.
///
/// Mnemai is how this app reaches the Aura memory layer — the same server the
/// TUI, web client and Droid attach, so one memory is shared across agents.
pub fn with_default_plugins(mut plugins: Plugins) -> Plugins {
    if plugins.mcp.contains_key("mnemai") {
        return plugins;
    }

    // Preferred: the launcher the other Aura agents use.
    if let Some(launcher) = mnemai_launcher() {
        plugins.mcp.insert(
            "mnemai".into(),
            McpServer {
                command: launcher,
                args: vec!["serve".into()],
                env: Default::default(),
                enabled: true,
                startup: Default::default(),
            },
        );
        return plugins;
    }

    // Fallback: a node-based server, if one was ever installed.
    for cmd in [
        "/mnt/bigdata/aura-mnemai/mcp-server.mjs",
        "/mnt/agentmem/mnemai/mcp-server.mjs",
        "/mnt/agentmem/tools/aura-mnemai/mcp-server.mjs",
    ] {
        if PathBuf::from(cmd).exists() {
            plugins.mcp.insert(
                "mnemai".into(),
                McpServer {
                    command: "node".into(),
                    args: vec![cmd.to_string()],
                    env: Default::default(),
                    enabled: true,
                startup: Default::default(),
                },
            );
            break;
        }
    }
    plugins
}

/// Absolute path to the `mnemai` launcher, when it is installed.
fn mnemai_launcher() -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let path = PathBuf::from(home).join(".local/bin/mnemai");
    path.exists().then(|| path.display().to_string())
}

/// Auto-attach the local `aura-chrome` MCP bridge when installed on the machine
/// (or declared in `~/.aura/mcp.json`), unless already configured.
pub fn with_chrome_plugin(mut plugins: Plugins) -> Plugins {
    if plugins.mcp.contains_key("aura_chrome") || plugins.mcp.contains_key("aura-chrome") {
        return plugins;
    }
    if let Some((name, server)) = detect_chrome_server() {
        plugins.mcp.insert(name, server);
    }
    plugins
}

/// Find the runnable `aura-chrome` MCP bridge on this machine.
pub fn detect_chrome_server() -> Option<(String, McpServer)> {
    for (name, server) in aura_code_servers() {
        if name == "aura_chrome" || name == "aura-chrome" {
            let arg_exists = server
                .args
                .first()
                .map(|p| Path::new(p).is_file())
                .unwrap_or(true);
            if arg_exists {
                return Some(("aura_chrome".into(), server));
            }
        }
    }
    for candidate in [
        "/mnt/bigdata/aura-chrome/bridge/server.mjs",
        "/mnt/bigdata/projects/aura-chrome/bridge/mcp.js",
    ] {
        if Path::new(candidate).is_file() {
            return Some((
                "aura_chrome".into(),
                McpServer {
                    command: "node".into(),
                    args: vec![candidate.into()],
                    env: Default::default(),
                    enabled: true,
                startup: Default::default(),
                },
            ));
        }
    }
    None
}

/// Reject launch commands that are clearly pasted docs, shell pipelines, comments,
/// or URLs rather than a stdio MCP executable.
pub fn validate_mcp_command(command: &str, args: &[String]) -> std::result::Result<(), String> {
    let cmd = command.trim();
    if cmd.is_empty() {
        return Err("MCP command cannot be empty".into());
    }
    if cmd.starts_with('#') {
        return Err("That looks like a shell comment (`# ...`), not an MCP command".into());
    }
    if cmd.starts_with("http://") || cmd.starts_with("https://") {
        return Err("That is a URL, not a stdio MCP launch command".into());
    }
    if args.iter().any(|a| a == "|") {
        return Err("Shell pipelines (`|`) are not valid MCP stdio commands".into());
    }
    if matches!(cmd, "npx" | "uvx" | "bunx") && args.iter().all(|a| a.starts_with('-')) {
        return Err(format!("`{cmd}` needs a package name argument"));
    }
    if cmd == "claude" && args.first().map(String::as_str) == Some("plugin") {
        return Err("`claude plugin install` is a CLI installer, not an MCP server".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-cfg-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        let mut c = Config {
            model: ModelChoice::V4Pro,
            system_prompt: "be brief".into(),
            show_hidden_files: true,
            ..Config::default()
        };
        c.save().unwrap();
        let loaded = Config::load().unwrap();
        assert_eq!(loaded.model, ModelChoice::V4Pro);
        assert_eq!(loaded.system_prompt, "be brief");
        assert!(loaded.show_hidden_files, "hidden-files preference must survive a save/load");
        // A config written before the key existed must default to off.
        assert!(!Config::default().show_hidden_files);
        assert!(Config::default().sidebar_open);
        assert_eq!(Config::default().theme, ThemeChoice::AuraCircle);
        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn all_studio_and_legacy_themes_round_trip_and_keep_legacy_configs_valid() {
        assert_eq!(
            ThemeChoice::studio_themes().len() + ThemeChoice::legacy_themes().len(),
            ThemeChoice::all().len()
        );
        for choice in ThemeChoice::all() {
            assert_eq!(ThemeChoice::from_slug(choice.slug()), Some(choice));
            let mut c = Config::default();
            c.theme = choice;
            let raw = toml::to_string(&c).unwrap();
            let parsed: Config = toml::from_str(&raw).unwrap();
            assert_eq!(parsed.theme, choice);
        }
        // Alias + legacy TOML compatibility.
        let alias_cfg: Config = toml::from_str("theme = \"aura-nature\"\n").unwrap();
        assert_eq!(alias_cfg.theme, ThemeChoice::Nature);
        let ember_cfg: Config = toml::from_str("theme = \"ember\"\n").unwrap();
        assert_eq!(ember_cfg.theme, ThemeChoice::Ember);
        assert!(ember_cfg.sidebar_open, "missing sidebar_open must default true");
        let closed_cfg: Config = toml::from_str("sidebar_open = false\n").unwrap();
        assert!(!closed_cfg.sidebar_open);
        assert_eq!(closed_cfg.active_profile, "default");
        assert_eq!(closed_cfg.profiles.len(), 3);
    }

    #[test]
    fn save_preserves_external_edit_as_conflict_backup() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-cfg-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);

        let mut c = Config { system_prompt: "mine".into(), ..Config::default() };
        c.save().unwrap();

        // External edit lands while the app holds its own snapshot.
        let path = dir.join("config.toml");
        std::fs::write(&path, "system_prompt = \"edited externally\"\n").unwrap();

        c.theme = ThemeChoice::Ember;
        c.save().unwrap();

        // Our save won, but the external edit survives in the backup.
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("ember"), "app save must land");
        let bak = std::fs::read_to_string(dir.join("config.toml.conflict.bak")).unwrap();
        assert!(bak.contains("edited externally"), "external edit must be backed up");

        std::env::remove_var("AURA_HARNESS_HOME");
    }

    #[test]
    fn plugins_round_trip_with_cmd_tool() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-plg-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        let mut p = Plugins::default();
        p.cmd.insert(
            "echo".into(),
            CommandTool {
                command: "/bin/echo".into(),
                args: vec![],
                description: "echo back".into(),
                schema: toml::Table::new(),
                enabled: true,
            },
        );
        p.save().unwrap();
        let loaded = Plugins::load().unwrap();
        assert_eq!(loaded.cmd["echo"].command, "/bin/echo");
        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn plugin_names_are_normalized() {
        assert_eq!(normalize_name("My Server"), "my_server");
        assert_eq!(normalize_name("  Rea!!  "), "rea");
        assert_eq!(normalize_name("unity-editor-mcp"), "unity_editor_mcp");
        assert_eq!(normalize_name("!!!"), "plugin");
    }

    #[test]
    fn plugin_names_derive_from_the_launch_line() {
        // Wrappers name nothing themselves.
        assert_eq!(derive_name("npx -y rea-agents mcp"), "rea_agents");
        assert_eq!(derive_name("uvx mcp-server-fetch"), "mcp_server_fetch");
        assert_eq!(derive_name("node /opt/tools/server.js"), "server_js");
        // A direct program names itself.
        assert_eq!(derive_name("unity mcp"), "unity");
        assert_eq!(derive_name("/opt/bin/unity  mcp"), "unity");
        assert_eq!(derive_name("  "), "plugin");
        // Quoted paths survive.
        assert_eq!(derive_name("\"/opt/my tools/serve\" --x"), "serve");
    }

    #[test]
    fn args_split_on_whitespace_and_respect_quotes() {
        assert_eq!(split_args("-y rea-agents mcp"), ["-y", "rea-agents", "mcp"]);
        assert_eq!(split_args("--path \"/a b/c\""), ["--path", "/a b/c"]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn saving_plugins_keeps_the_explanatory_header() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-hdr-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);

        let mut plugins = Plugins::default();
        plugins.mcp.insert(
            "mnemai".into(),
            McpServer {
                command: "/bin/mnemai".into(),
                args: vec!["serve".into()],
                env: Default::default(),
                enabled: true,
                startup: Default::default(),
            },
        );
        plugins.save().unwrap();

        let text = std::fs::read_to_string(dir.join("plugins.toml")).unwrap();
        assert!(text.starts_with("# Aura Harness plugins"));
        assert!(text.contains("[mcp.mnemai]"));

        // And the file still parses back into the same set.
        let loaded = Plugins::load().unwrap();
        assert_eq!(loaded.mcp["mnemai"].command, "/bin/mnemai");

        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn aura_code_servers_are_imported_and_missing_config_is_fine() {
        let dir = std::env::temp_dir().join(format!("aura-harness-aura-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(".aura")).unwrap();

        // Absent file: empty, not an error.
        assert!(aura_code_servers_in(&dir).is_empty());

        std::fs::write(
            dir.join(".aura/mcp.json"),
            r#"{"mcpServers":{
                "my-unity": {"command":"unity","args":["mcp"]},
                "remote": {"url":"https://example.test/mcp"},
                "plain": {"command":"/bin/tool","args":[],"env":{"K":"v"}}
            }}"#,
        )
        .unwrap();

        let mut found = aura_code_servers_in(&dir);
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "my_unity");
        assert_eq!(found[0].1.command, "unity");
        assert_eq!(found[0].1.args, ["mcp"]);
        assert_eq!(found[1].1.env["K"], "v");
        assert!(found.iter().all(|(_, s)| s.enabled));

        // Garbage is ignored rather than panicking.
        std::fs::write(dir.join(".aura/mcp.json"), "not json").unwrap();
        assert!(aura_code_servers_in(&dir).is_empty());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn default_plugins_never_override_explicit_config() {
        let mut plugins = Plugins::default();
        plugins.mcp.insert(
            "mnemai".into(),
            McpServer {
                command: "/custom/mnemai".into(),
                args: vec!["serve".into()],
                env: Default::default(),
                enabled: true,
                startup: Default::default(),
            },
        );
        let out = with_default_plugins(plugins);
        assert_eq!(out.mcp["mnemai"].command, "/custom/mnemai");
        assert_eq!(out.mcp.len(), 1);
    }

    #[test]
    fn default_plugins_attach_a_memory_server_when_present() {
        // Only asserts the shape: whichever branch fires on this machine, an
        // attached server must be a runnable command, not a bare name.
        let out = with_default_plugins(Plugins::default());
        if let Some(server) = out.mcp.get("mnemai") {
            assert!(!server.command.trim().is_empty());
            assert!(server.enabled);
        }
    }

    #[test]
    fn ensure_templates_writes_once_and_never_clobbers() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-tpl-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);

        ensure_templates().unwrap();
        assert!(dir.join("plugins.toml").exists());
        assert!(dir.join("config.toml").exists());

        // A user edit must survive a second run.
        std::fs::write(dir.join("plugins.toml"), "# mine\n").unwrap();
        ensure_templates().unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("plugins.toml")).unwrap(),
            "# mine\n"
        );

        // The template must parse as a valid (empty) plugin set.
        let parsed: Plugins = toml::from_str(PLUGINS_TEMPLATE).unwrap();
        assert!(parsed.mcp.is_empty() && parsed.cmd.is_empty());

        std::env::remove_var("AURA_HARNESS_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn credentials_round_trip() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-harness-cred-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", &dir);
        // Isolate the universal store too: a real ~/.aura/keys.json would
        // (correctly) outrank this legacy fallback.
        std::env::set_var("AURA_HOME", dir.join("aura"));
        std::env::remove_var("DEEPSEEK_API_KEY");
        store_api_key("sk-test-000").unwrap();
        let meta = std::fs::metadata(dir.join("credentials")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(load_api_key().as_deref(), Some("sk-test-000"));
        std::env::remove_var("AURA_HARNESS_HOME");
        std::env::remove_var("AURA_HOME");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn validates_mcp_launch_commands_and_named_keys() {
        assert!(validate_mcp_command("#", &["comment".into()]).is_err());
        assert!(validate_mcp_command("https://github.com/a/b", &[]).is_err());
        assert!(validate_mcp_command("curl", &["|".into(), "bash".into()]).is_err());
        assert!(validate_mcp_command("npx", &["-y".into()]).is_err());
        assert!(validate_mcp_command("claude", &["plugin".into(), "install".into()]).is_err());
        assert!(validate_mcp_command("npx", &["-y".into(), "pkg-mcp".into()]).is_ok());

        let _lock = crate::env_lock::guard();
        let prev_ds = std::env::var_os("DEEPSEEK_API_KEY");
        let prev_zhipu = std::env::var_os("ZHIPU_CODING_BASE_URL");
        let prev_ali = std::env::var_os("ALIBABA_API_KEY");
        std::env::remove_var("DEEPSEEK_API_KEY");
        std::env::remove_var("ZHIPU_CODING_BASE_URL");
        std::env::remove_var("ALIBABA_API_KEY");
        let dir = std::env::temp_dir().join(format!("aura-keys-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HARNESS_HOME", dir.join("cfg"));
        std::env::set_var("AURA_HOME", dir.join("aura"));
        store_api_key("sk-legacy-ds").unwrap();
        // Legacy DeepSeek credentials file must NOT satisfy other env keys or BASE_URLs.
        assert_eq!(load_api_key_named("DEEPSEEK_API_KEY").as_deref(), Some("sk-legacy-ds"));
        assert_eq!(load_api_key_named("ZHIPU_CODING_BASE_URL"), None);

        save_key_named("ALIBABA_API_KEY", "sk-ali-test").unwrap();
        assert_eq!(load_api_key_named("ALIBABA_API_KEY").as_deref(), Some("sk-ali-test"));
        save_key_named("ALIBABA_API_KEY", "").unwrap();
        assert_eq!(load_api_key_named("ALIBABA_API_KEY"), None);

        std::env::remove_var("AURA_HARNESS_HOME");
        std::env::remove_var("AURA_HOME");
        match prev_ds {
            Some(v) => std::env::set_var("DEEPSEEK_API_KEY", v),
            None => std::env::remove_var("DEEPSEEK_API_KEY"),
        }
        match prev_zhipu {
            Some(v) => std::env::set_var("ZHIPU_CODING_BASE_URL", v),
            None => std::env::remove_var("ZHIPU_CODING_BASE_URL"),
        }
        match prev_ali {
            Some(v) => std::env::set_var("ALIBABA_API_KEY", v),
            None => std::env::remove_var("ALIBABA_API_KEY"),
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
