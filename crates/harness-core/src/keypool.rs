//! Multi-account API key pools with automatic daily-limit / rate-limit failover.
//!
//! Stores per-provider key pools in `~/.aura/key_pools.json` (mode 0600) while
//! keeping `~/.aura/keys.json` in sync with the currently active healthy key so
//! `aura-code` and single-key callers work transparently alongside the pool.
//! Cooldown timestamps are persisted by key fingerprint (never raw secrets) in
//! `~/.aura/key_pool_state.json` (mode 0600).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{aura_home, load_api_key_named, load_dotenv, save_key_named};

/// Default 4 Gmail account labels pre-populated in the multi-key UI.
pub const DEFAULT_ACCOUNT_SLOTS: [&str; 4] = [
    "milodule3@gmail.com",
    "leanproiq@gmail.com",
    "miryana963@gmail.com",
    "dukezr78@gmail.com",
];

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySlot {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotStatusKind {
    Active,
    Standby,
    Cooldown {
        remaining_secs: u64,
        daily: bool,
        reason: String,
    },
    Disabled,
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRuntime {
    pub index: usize,
    pub label: String,
    pub masked_key: String,
    pub has_key: bool,
    pub enabled: bool,
    pub status: SlotStatusKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSummary {
    pub env_name: String,
    pub total_configured: usize,
    pub healthy_count: usize,
    pub active_label: Option<String>,
    pub slots: Vec<SlotRuntime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySwitchNotice {
    pub env_name: String,
    pub from_label: String,
    pub to_label: Option<String>,
    pub reason: String,
    pub healthy_left: usize,
    pub total: usize,
}

impl KeySwitchNotice {
    pub fn summary_line(&self) -> String {
        match &self.to_label {
            Some(next) => format!(
                "Switched {} from {} → {} ({} · {}/{} keys ready)",
                self.env_name, self.from_label, next, self.reason, self.healthy_left, self.total
            ),
            None => format!(
                "{} exhausted on {} ({} · 0/{} keys ready)",
                self.env_name, self.from_label, self.reason, self.total
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedCooldown {
    until_unix: u64,
    status: u16,
    reason: String,
    #[serde(default)]
    daily: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedPoolState {
    /// `env_name -> (fingerprint -> cooldown)`
    #[serde(default)]
    cooldowns: BTreeMap<String, BTreeMap<String, PersistedCooldown>>,
    /// `env_name -> preferred active fingerprint`
    #[serde(default)]
    active_fp: BTreeMap<String, String>,
}

#[derive(Default)]
struct HomeRuntime {
    loaded_from_disk: bool,
    state: PersistedPoolState,
}

static RUNTIME: RwLock<BTreeMap<PathBuf, HomeRuntime>> = RwLock::new(BTreeMap::new());

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Seconds remaining until the next UTC midnight, clamped to `[3600, 86400]`.
fn secs_until_next_utc_day(now: u64) -> u64 {
    let rem = 86_400 - (now % 86_400);
    rem.clamp(3_600, 86_400)
}

/// Deterministic 64-bit FNV-1a hex fingerprint so secrets never touch state files.
pub fn key_fingerprint(key: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.trim().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Mask an API key for safe display in the UI (`sk-or-…9f2a`).
pub fn mask_key(key: &str) -> String {
    let k = key.trim();
    if k.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = k.chars().collect();
    if chars.len() <= 10 {
        return "••••••••".to_string();
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

fn pools_path_in(home: &Path) -> PathBuf {
    home.join("key_pools.json")
}

fn state_path_in(home: &Path) -> PathBuf {
    home.join("key_pool_state.json")
}

fn write_private_file(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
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
        f.write_all(content.as_bytes())?;
        f.flush()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, content)?;
    }
    std::fs::rename(&tmp, path)
}

fn load_pools_map(home: &Path) -> BTreeMap<String, Vec<KeySlot>> {
    let path = pools_path_in(home);
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str::<BTreeMap<String, Vec<KeySlot>>>(&text).unwrap_or_default()
}

fn with_home_state<R>(home: &Path, mutate: bool, f: impl FnOnce(&mut PersistedPoolState) -> R) -> R {
    let mut guard = RUNTIME.write().unwrap_or_else(|p| p.into_inner());
    let entry = guard.entry(home.to_path_buf()).or_default();
    if !entry.loaded_from_disk {
        if let Ok(text) = std::fs::read_to_string(state_path_in(home)) {
            if let Ok(parsed) = serde_json::from_str::<PersistedPoolState>(&text) {
                entry.state = parsed;
            }
        }
        entry.loaded_from_disk = true;
    }
    let out = f(&mut entry.state);
    if mutate {
        if let Ok(text) = serde_json::to_string_pretty(&entry.state) {
            let _ = write_private_file(&state_path_in(home), &text);
        }
    }
    out
}

/// Split a value that may contain multiple keys separated by newlines or commas.
fn split_multi_keys(raw: &str) -> Vec<String> {
    raw.split(['\n', '\r', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Discover any extra keys from `keys.json`, numbered env vars (`FOO_API_KEY_2`), or `.env`.
fn fallback_keys_for_env(env_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    if let Some(primary) = load_api_key_named(env_name) {
        for k in split_multi_keys(&primary) {
            if seen.insert(k.clone()) {
                out.push(k);
            }
        }
    }
    let dotenv = load_dotenv();
    for idx in 1..=8 {
        let numbered = format!("{env_name}_{idx}");
        if let Ok(v) = std::env::var(&numbered) {
            for k in split_multi_keys(&v) {
                if seen.insert(k.clone()) {
                    out.push(k);
                }
            }
        }
        if let Some(v) = dotenv.get(&numbered) {
            for k in split_multi_keys(v) {
                if seen.insert(k.clone()) {
                    out.push(k);
                }
            }
        }
    }
    out
}

/// Merged slots for UI editing — always exposes at least the 4 default Gmail
/// account slots (`milodule3`, `leanproiq`, `miryana963`, `dukezr78`) and folds
/// in any single key already present in `keys.json` or env vars.
pub fn editable_slots_for_env(env_name: &str) -> Vec<KeySlot> {
    let env_name = env_name.trim();
    if env_name.is_empty() {
        return Vec::new();
    }
    let home = aura_home();
    let map = load_pools_map(&home);
    let mut slots = map.get(env_name).cloned().unwrap_or_default();

    // Ensure any key already in keys.json / env is represented in the pool.
    let mut existing_keys: BTreeSet<String> = slots
        .iter()
        .map(|s| s.key.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();

    for extra in fallback_keys_for_env(env_name) {
        if existing_keys.contains(&extra) {
            continue;
        }
        existing_keys.insert(extra.clone());
        if let Some(empty_slot) = slots.iter_mut().find(|s| s.key.trim().is_empty()) {
            empty_slot.key = extra;
            empty_slot.enabled = true;
        } else {
            let label = DEFAULT_ACCOUNT_SLOTS
                .get(slots.len())
                .copied()
                .map(str::to_string)
                .unwrap_or_else(|| format!("Account #{}", slots.len() + 1));
            slots.push(KeySlot {
                label,
                key: extra,
                enabled: true,
            });
        }
    }

    while slots.len() < DEFAULT_ACCOUNT_SLOTS.len() {
        let idx = slots.len();
        slots.push(KeySlot {
            label: DEFAULT_ACCOUNT_SLOTS[idx].to_string(),
            key: String::new(),
            enabled: true,
        });
    }
    for (idx, slot) in slots.iter_mut().enumerate() {
        if slot.label.trim().is_empty() {
            slot.label = DEFAULT_ACCOUNT_SLOTS
                .get(idx)
                .copied()
                .map(str::to_string)
                .unwrap_or_else(|| format!("Account #{}", idx + 1));
        }
    }
    slots
}

/// Active non-empty enabled slots for `env_name`, deduplicated by key value.
pub fn configured_slots_for_env(env_name: &str) -> Vec<KeySlot> {
    let mut seen = BTreeSet::new();
    editable_slots_for_env(env_name)
        .into_iter()
        .filter(|s| s.enabled && !s.key.trim().is_empty())
        .filter_map(|mut s| {
            s.key = s.key.trim().to_string();
            s.label = s.label.trim().to_string();
            if seen.insert(s.key.clone()) {
                Some(s)
            } else {
                None
            }
        })
        .collect()
}

/// Save the full slot list for `env_name` (`~/.aura/key_pools.json`, 0600) and
/// keep `~/.aura/keys.json` synced to the active healthy key.
pub fn save_slots_for_env(env_name: &str, slots: &[KeySlot]) -> std::io::Result<()> {
    let env_name = env_name.trim();
    if env_name.is_empty() {
        return Ok(());
    }
    for s in slots {
        if let Err(msg) = crate::config::validate_key_value(env_name, &s.key) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg));
        }
    }
    let home = aura_home();
    let mut map = load_pools_map(&home);
    let cleaned: Vec<KeySlot> = slots
        .iter()
        .enumerate()
        .map(|(idx, s)| KeySlot {
            label: if s.label.trim().is_empty() {
                DEFAULT_ACCOUNT_SLOTS
                    .get(idx)
                    .copied()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Account #{}", idx + 1))
            } else {
                s.label.trim().to_string()
            },
            key: s.key.trim().to_string(),
            enabled: s.enabled,
        })
        .collect();

    if cleaned.iter().all(|s| s.key.is_empty()) {
        map.remove(env_name);
    } else {
        map.insert(env_name.to_string(), cleaned.clone());
    }
    let json_text = serde_json::to_string_pretty(&map)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    write_private_file(&pools_path_in(&home), &json_text)?;

    // Sync the preferred healthy key (or empty string if cleared) into keys.json.
    let now = now_unix();
    let chosen_sync = with_home_state(&home, false, |st| {
        let cds = st.cooldowns.get(env_name);
        let preferred_fp = st.active_fp.get(env_name);
        let enabled_non_empty: Vec<&KeySlot> = cleaned
            .iter()
            .filter(|s| s.enabled && !s.key.is_empty())
            .collect();
        if let Some(fp) = preferred_fp {
            if let Some(hit) = enabled_non_empty.iter().find(|s| {
                &key_fingerprint(&s.key) == fp
                    && cds
                        .and_then(|m| m.get(fp))
                        .is_none_or(|c| c.until_unix <= now)
            }) {
                return Some(hit.key.clone());
            }
        }
        enabled_non_empty
            .iter()
            .find(|s| {
                let fp = key_fingerprint(&s.key);
                cds.and_then(|m| m.get(&fp))
                    .is_none_or(|c| c.until_unix <= now)
            })
            .or_else(|| enabled_non_empty.first())
            .map(|s| s.key.clone())
    });

    save_key_named(env_name, chosen_sync.as_deref().unwrap_or(""))?;
    Ok(())
}

/// Append or update a single key without wiping the other slots in the pool.
pub fn upsert_single_key(env_name: &str, key: &str, label_hint: Option<&str>) -> std::io::Result<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let mut slots = editable_slots_for_env(env_name);
    if let Some(existing) = slots.iter_mut().find(|s| s.key.trim() == trimmed) {
        existing.enabled = true;
        if let Some(lbl) = label_hint.filter(|l| !l.trim().is_empty()) {
            existing.label = lbl.trim().to_string();
        }
        return save_slots_for_env(env_name, &slots);
    }
    if let Some(lbl) = label_hint.filter(|l| !l.trim().is_empty()) {
        if let Some(by_label) = slots
            .iter_mut()
            .find(|s| s.label.eq_ignore_ascii_case(lbl.trim()))
        {
            by_label.key = trimmed.to_string();
            by_label.enabled = true;
            return save_slots_for_env(env_name, &slots);
        }
    }
    if let Some(empty) = slots.iter_mut().find(|s| s.key.trim().is_empty()) {
        empty.key = trimmed.to_string();
        empty.enabled = true;
    } else {
        let idx = slots.len();
        slots.push(KeySlot {
            label: label_hint
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| format!("Account #{}", idx + 1)),
            key: trimmed.to_string(),
            enabled: true,
        });
    }
    save_slots_for_env(env_name, &slots)
}

/// Select the currently active healthy API key for `env_name`.
/// If all configured keys are cooling down, returns the soonest-expiring key so
/// callers still see the provider as configured rather than "missing key".
pub fn select_key_for_env(env_name: &str) -> Option<String> {
    let slots = configured_slots_for_env(env_name);
    if slots.is_empty() {
        return None;
    }
    let home = aura_home();
    let now = now_unix();
    with_home_state(&home, false, |st| {
        let cds = st.cooldowns.get(env_name);
        if let Some(active_fp) = st.active_fp.get(env_name) {
            if let Some(s) = slots.iter().find(|s| {
                &key_fingerprint(&s.key) == active_fp
                    && cds
                        .and_then(|m| m.get(active_fp))
                        .is_none_or(|c| c.until_unix <= now)
            }) {
                return Some(s.key.clone());
            }
        }
        if let Some(healthy) = slots.iter().find(|s| {
            let fp = key_fingerprint(&s.key);
            cds.and_then(|m| m.get(&fp))
                .is_none_or(|c| c.until_unix <= now)
        }) {
            return Some(healthy.key.clone());
        }
        // All keys are on cooldown: return the one whose cooldown expires soonest.
        slots
            .iter()
            .min_by_key(|s| {
                let fp = key_fingerprint(&s.key);
                cds.and_then(|m| m.get(&fp))
                    .map(|c| c.until_unix)
                    .unwrap_or(0)
            })
            .map(|s| s.key.clone())
    })
}

/// Ordered `(env_name, label, key)` candidates to try for a model on one turn.
/// Starts at the active healthy slot, followed by remaining healthy standby
/// slots (deduplicated across fallback env names for the same provider). Only
/// falls back to the soonest-expiring cooled-down key if zero healthy keys
/// remain.
pub fn ordered_candidates_for_model(
    model_id: Option<&str>,
    fallback_key: &str,
) -> (Option<String>, Vec<(String, String, String)>) {
    let Some(mid) = model_id.map(str::trim).filter(|m| !m.is_empty()) else {
        return (
            None,
            vec![(String::new(), "default".into(), fallback_key.to_string())],
        );
    };
    let envs = crate::provider::api_envs_for_model(mid);
    let primary_env = envs.first().cloned();
    let home = aura_home();
    let now = now_unix();

    let mut per_env_ordered: Vec<(String, String, String)> = Vec::new();
    let mut cooled_pool: Vec<(u64, String, String, String)> = Vec::new();
    let mut seen_fps = BTreeSet::new();

    with_home_state(&home, false, |st| {
        for env_name in &envs {
            let slots = configured_slots_for_env(env_name);
            if slots.is_empty() {
                continue;
            }
            let cds = st.cooldowns.get(env_name);
            let start_idx = st
                .active_fp
                .get(env_name)
                .and_then(|fp| slots.iter().position(|s| &key_fingerprint(&s.key) == fp))
                .unwrap_or(0);

            for offset in 0..slots.len() {
                let s = &slots[(start_idx + offset) % slots.len()];
                let fp = key_fingerprint(&s.key);
                if !seen_fps.insert(fp.clone()) {
                    continue;
                }
                if let Some(c) = cds.and_then(|m| m.get(&fp)).filter(|c| c.until_unix > now) {
                    cooled_pool.push((c.until_unix, env_name.clone(), s.label.clone(), s.key.clone()));
                } else {
                    per_env_ordered.push((env_name.clone(), s.label.clone(), s.key.clone()));
                }
            }
        }
    });

    if !per_env_ordered.is_empty() {
        return (primary_env, per_env_ordered);
    }
    if !cooled_pool.is_empty() {
        cooled_pool.sort_by_key(|c| c.0);
        let (_, env, lbl, key) = cooled_pool.remove(0);
        return (Some(env.clone()), vec![(env, lbl, key)]);
    }
    (
        primary_env.clone(),
        vec![(
            primary_env.unwrap_or_default(),
            "primary".into(),
            fallback_key.to_string(),
        )],
    )
}

/// True when the error represents an exhausted daily/credit cap where
/// retrying the exact same key immediately with a short backoff cannot help.
pub fn is_daily_exhaustion(status: u16, message: &str) -> bool {
    classify_quota_failure(status, message, 0).is_some_and(|(_, daily, _)| daily)
}

/// Classify an API error into `Some((cooldown_secs, is_daily, short_reason))`
/// when rotating to the next account key in the pool is appropriate.
pub fn classify_quota_failure(status: u16, message: &str, now: u64) -> Option<(u64, bool, String)> {
    let lower = message.to_ascii_lowercase();

    let mentions_daily_or_credits = [
        "per-day",
        "per day",
        "per_day",
        "perday",
        "daily",
        "limit_rpd",
        "rpd",
        "tpd",
        "tokens per day",
        "requests per day",
        "generate_requests_per_day",
        "generaterequestsperday",
        "free-models-per-day",
        "free tier",
        "insufficient",
        "credits",
        "credit balance",
        "exceeded your current quota",
        "quota exceeded",
        "limit reached",
        "usage limit",
        "exhausted",
        "billing",
        "spend limit",
        "out of balance",
    ]
    .iter()
    .any(|needle| lower.contains(needle));

    let mentions_rate = [
        "rate limit",
        "rate_limit",
        "ratelimit",
        "resource_exhausted",
        "too many requests",
        "throttl",
    ]
    .iter()
    .any(|needle| lower.contains(needle));

    let mentions_auth = [
        "invalid_token",
        "invalid api key",
        "invalid_api_key",
        "authentication",
        "unauthorized",
        "expired",
        "revoked",
        "suspended",
        "permission_denied",
        "api key not valid",
    ]
    .iter()
    .any(|needle| lower.contains(needle));

    match status {
        402 => Some((
            secs_until_next_utc_day(now),
            true,
            "daily/credit quota exhausted (402)".into(),
        )),
        429 => {
            if mentions_daily_or_credits {
                Some((
                    secs_until_next_utc_day(now),
                    true,
                    "daily limit reached (429)".into(),
                ))
            } else {
                Some((65, false, "rate limit hit (429)".into()))
            }
        }
        401 | 403 if mentions_daily_or_credits => Some((
            secs_until_next_utc_day(now),
            true,
            format!("quota/plan limit ({status})"),
        )),
        401 | 403 => Some((3_600, false, format!("key rejected ({status})"))),
        400 if mentions_auth || mentions_daily_or_credits => {
            // Google Gemini returns 400 API_KEY_INVALID for bad keys.
            Some((3_600, mentions_daily_or_credits, "key/quota error (400)".into()))
        }
        0 if mentions_daily_or_credits => Some((
            secs_until_next_utc_day(now),
            true,
            "stream daily/credit limit".into(),
        )),
        0 if mentions_rate => Some((65, false, "stream rate limit".into())),
        _ => None,
    }
}

/// Record a quota / rate-limit / auth failure on `failed_key` and rotate to the
/// next healthy key in `env_name`'s pool.
pub fn report_key_failure(
    env_name: &str,
    failed_key: &str,
    status: u16,
    message: &str,
) -> Option<KeySwitchNotice> {
    let env_name = env_name.trim();
    if env_name.is_empty() || failed_key.trim().is_empty() {
        return None;
    }
    let now = now_unix();
    let (cooldown_secs, daily, reason) = classify_quota_failure(status, message, now)?;

    let slots = configured_slots_for_env(env_name);
    if slots.is_empty() {
        return None;
    }
    let failed_fp = key_fingerprint(failed_key);
    let from_label = slots
        .iter()
        .find(|s| key_fingerprint(&s.key) == failed_fp)
        .map(|s| s.label.clone())
        .unwrap_or_else(|| mask_key(failed_key));

    let home = aura_home();
    let (next_slot, healthy_left) = with_home_state(&home, true, |st| {
        st.cooldowns
            .entry(env_name.to_string())
            .or_default()
            .insert(
                failed_fp.clone(),
                PersistedCooldown {
                    until_unix: now + cooldown_secs,
                    status,
                    reason: reason.clone(),
                    daily,
                },
            );

        let failed_pos = slots
            .iter()
            .position(|s| key_fingerprint(&s.key) == failed_fp)
            .unwrap_or(0);
        let cds = st.cooldowns.get(env_name);

        let mut chosen: Option<KeySlot> = None;
        let mut healthy_total = 0usize;
        for offset in 1..=slots.len() {
            let cand = &slots[(failed_pos + offset) % slots.len()];
            let fp = key_fingerprint(&cand.key);
            let ok = cds
                .and_then(|m| m.get(&fp))
                .is_none_or(|c| c.until_unix <= now);
            if ok {
                healthy_total += 1;
                if chosen.is_none() {
                    chosen = Some(cand.clone());
                }
            }
        }
        if let Some(ref c) = chosen {
            st.active_fp
                .insert(env_name.to_string(), key_fingerprint(&c.key));
        }
        (chosen, healthy_total)
    });

    if let Some(ref next) = next_slot {
        let _ = save_key_named(env_name, &next.key);
    }

    Some(KeySwitchNotice {
        env_name: env_name.to_string(),
        from_label,
        to_label: next_slot.map(|s| s.label),
        reason,
        healthy_left,
        total: slots.len(),
    })
}

/// Manually rotate `env_name` to the next healthy key in the pool.
pub fn rotate_next(env_name: &str) -> Option<String> {
    let slots = configured_slots_for_env(env_name);
    if slots.len() < 2 {
        return slots.first().map(|s| s.label.clone());
    }
    let home = aura_home();
    let now = now_unix();
    let next = with_home_state(&home, true, |st| {
        let cur_pos = st
            .active_fp
            .get(env_name)
            .and_then(|fp| slots.iter().position(|s| &key_fingerprint(&s.key) == fp))
            .unwrap_or(0);
        let cds = st.cooldowns.get(env_name);
        for offset in 1..=slots.len() {
            let cand = &slots[(cur_pos + offset) % slots.len()];
            let fp = key_fingerprint(&cand.key);
            if cds
                .and_then(|m| m.get(&fp))
                .is_none_or(|c| c.until_unix <= now)
            {
                st.active_fp.insert(env_name.to_string(), fp);
                return Some(cand.clone());
            }
        }
        let fallback = &slots[(cur_pos + 1) % slots.len()];
        st.active_fp
            .insert(env_name.to_string(), key_fingerprint(&fallback.key));
        Some(fallback.clone())
    });
    if let Some(ref s) = next {
        let _ = save_key_named(env_name, &s.key);
    }
    next.map(|s| s.label)
}

/// Clear all active rate/daily cooldowns for `env_name`.
pub fn clear_cooldowns(env_name: &str) {
    let home = aura_home();
    with_home_state(&home, true, |st| {
        st.cooldowns.remove(env_name);
    });
}

/// Live UI status snapshot for `env_name` (active slot, standby slots, cooldown timers).
pub fn pool_summary_for_env(env_name: &str) -> PoolSummary {
    let editable = editable_slots_for_env(env_name);
    let configured = configured_slots_for_env(env_name);
    let active_key = select_key_for_env(env_name);
    let active_fp = active_key.as_deref().map(key_fingerprint);
    let home = aura_home();
    let now = now_unix();

    with_home_state(&home, false, |st| {
        let cds = st.cooldowns.get(env_name);
        let mut healthy_count = 0usize;
        for c in &configured {
            let fp = key_fingerprint(&c.key);
            if cds
                .and_then(|m| m.get(&fp))
                .is_none_or(|cd| cd.until_unix <= now)
            {
                healthy_count += 1;
            }
        }

        let mut active_label = None;
        let mut runtime_slots = Vec::with_capacity(editable.len());
        for (index, s) in editable.iter().enumerate() {
            let trimmed = s.key.trim();
            if trimmed.is_empty() {
                runtime_slots.push(SlotRuntime {
                    index,
                    label: s.label.clone(),
                    masked_key: String::new(),
                    has_key: false,
                    enabled: s.enabled,
                    status: SlotStatusKind::Empty,
                });
                continue;
            }
            if !s.enabled {
                runtime_slots.push(SlotRuntime {
                    index,
                    label: s.label.clone(),
                    masked_key: mask_key(trimmed),
                    has_key: true,
                    enabled: false,
                    status: SlotStatusKind::Disabled,
                });
                continue;
            }
            let fp = key_fingerprint(trimmed);
            let cd = cds.and_then(|m| m.get(&fp)).filter(|c| c.until_unix > now);
            let status = if let Some(c) = cd {
                SlotStatusKind::Cooldown {
                    remaining_secs: c.until_unix.saturating_sub(now),
                    daily: c.daily,
                    reason: c.reason.clone(),
                }
            } else if active_fp.as_deref() == Some(fp.as_str()) {
                active_label = Some(s.label.clone());
                SlotStatusKind::Active
            } else {
                SlotStatusKind::Standby
            };
            runtime_slots.push(SlotRuntime {
                index,
                label: s.label.clone(),
                masked_key: mask_key(trimmed),
                has_key: true,
                enabled: true,
                status,
            });
        }

        PoolSummary {
            env_name: env_name.to_string(),
            total_configured: configured.len(),
            healthy_count,
            active_label,
            slots: runtime_slots,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_account_pool_rotates_across_daily_429_and_402_limits() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-keypool-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HOME", &dir);
        std::env::set_var("AURA_HARNESS_HOME", dir.join("harness"));

        let slots = vec![
            KeySlot {
                label: "milodule3@gmail.com".into(),
                key: "kilo-key-account-111111".into(),
                enabled: true,
            },
            KeySlot {
                label: "leanproiq@gmail.com".into(),
                key: "kilo-key-account-222222".into(),
                enabled: true,
            },
            KeySlot {
                label: "miryana963@gmail.com".into(),
                key: "kilo-key-account-333333".into(),
                enabled: true,
            },
            KeySlot {
                label: "dukezr78@gmail.com".into(),
                key: "kilo-key-account-444444".into(),
                enabled: true,
            },
        ];
        save_slots_for_env("KILOCODE_API_KEY", &slots).unwrap();

        assert_eq!(
            select_key_for_env("KILOCODE_API_KEY").as_deref(),
            Some("kilo-key-account-111111")
        );
        assert_eq!(
            load_api_key_named("KILOCODE_API_KEY").as_deref(),
            Some("kilo-key-account-111111")
        );

        // Account 1 hits daily free limit -> switches to Account 2 (leanproiq)
        let n1 = report_key_failure(
            "KILOCODE_API_KEY",
            "kilo-key-account-111111",
            429,
            "Rate limit exceeded: free-models-per-day",
        )
        .expect("must rotate on daily 429");
        assert_eq!(n1.from_label, "milodule3@gmail.com");
        assert_eq!(n1.to_label.as_deref(), Some("leanproiq@gmail.com"));
        assert_eq!(n1.healthy_left, 3);
        assert_eq!(
            select_key_for_env("KILOCODE_API_KEY").as_deref(),
            Some("kilo-key-account-222222")
        );
        // keys.json also updates automatically for aura-code compatibility
        assert_eq!(
            load_api_key_named("KILOCODE_API_KEY").as_deref(),
            Some("kilo-key-account-222222")
        );

        let (_, candidates) =
        ordered_candidates_for_model(Some("kilocode/kilo-auto/free"), "fallback");
    assert_eq!(candidates.len(), 3);
    assert_eq!(candidates[0].1, "leanproiq@gmail.com");

    // Account 2 hits 402 credit limit -> switches to Account 3 (miryana963)
        let n2 = report_key_failure(
            "KILOCODE_API_KEY",
            "kilo-key-account-222222",
            402,
            "Insufficient daily free credits",
        )
        .expect("must rotate on 402");
        assert_eq!(n2.to_label.as_deref(), Some("miryana963@gmail.com"));
        assert_eq!(n2.healthy_left, 2);

        // Account 3 hits burst 429 -> switches to Account 4 (dukezr78)
        let n3 = report_key_failure(
            "KILOCODE_API_KEY",
            "kilo-key-account-333333",
            429,
            "Too many requests",
        )
        .expect("must rotate on burst 429");
        assert_eq!(n3.to_label.as_deref(), Some("dukezr78@gmail.com"));
        assert_eq!(n3.healthy_left, 1);

        let summary = pool_summary_for_env("KILOCODE_API_KEY");
        assert_eq!(summary.total_configured, 4);
        assert_eq!(summary.healthy_count, 1);
        assert_eq!(summary.active_label.as_deref(), Some("dukezr78@gmail.com"));

        // Clear cooldowns restores 4/4
        clear_cooldowns("KILOCODE_API_KEY");
        let reset = pool_summary_for_env("KILOCODE_API_KEY");
        assert_eq!(reset.healthy_count, 4);

        std::env::remove_var("AURA_HOME");
        std::env::remove_var("AURA_HARNESS_HOME");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn non_quota_400_does_not_burn_key_pool() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-keypool-400-{}", uuid::Uuid::new_v4()));
        std::env::set_var("AURA_HOME", &dir);
        save_key_named("OPENROUTER_API_KEY", "sk-or-v1-singlekey123456").unwrap();

        let slots = editable_slots_for_env("OPENROUTER_API_KEY");
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[0].label, "milodule3@gmail.com");
        assert_eq!(slots[0].key, "sk-or-v1-singlekey123456");

        let ignored = report_key_failure(
            "OPENROUTER_API_KEY",
            "sk-or-v1-singlekey123456",
            400,
            "tools.function.parameters is not a valid json schema",
        );
        assert!(ignored.is_none(), "schema 400 must not mark key exhausted");

        std::env::remove_var("AURA_HOME");
        let _ = std::fs::remove_dir_all(dir);
    }
}
