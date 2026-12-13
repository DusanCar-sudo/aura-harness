//! Visual Cron & Automations Engine.
//!
//! Supports human-readable schedules (`EveryMinutes`, `Daily`, `Weekly`) plus
//! full 5-field POSIX cron expressions (`min hour dom mon dow`), atomic JSON
//! persistence at `<config_dir>/automations.json` (or `$AURA_AUTOMATIONS_PATH`),
//! run history logs, and async execution of both Shell commands (honoring the
//! active `ExecutionTargetKind`) and AI Prompt turns.

use crate::api::{stream_chat, ChatOptions, Message, StreamEvent};
use crate::builtins::BuiltinTool;
use crate::error::{Error, Result};
use crate::targets::ExecutionTargetKind;
use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_HISTORY_ENTRIES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CronSchedule {
    EveryMinutes {
        minutes: u64,
    },
    Daily {
        hour: u8,
        minute: u8,
    },
    Weekly {
        /// 0 = Sun, 1 = Mon, ..., 6 = Sat.
        weekday: u8,
        hour: u8,
        minute: u8,
    },
    CronExpr {
        expr: String,
    },
}

impl Default for CronSchedule {
    fn default() -> Self {
        CronSchedule::Daily { hour: 9, minute: 0 }
    }
}

impl CronSchedule {
    pub fn label(&self) -> String {
        match self {
            CronSchedule::EveryMinutes { minutes } => {
                let m = (*minutes).max(1);
                if m == 60 {
                    "Every hour".into()
                } else if m % 60 == 0 {
                    format!("Every {}h", m / 60)
                } else {
                    format!("Every {m}m")
                }
            }
            CronSchedule::Daily { hour, minute } => format!("Daily {:02}:{:02}", hour % 24, minute % 60),
            CronSchedule::Weekly {
                weekday,
                hour,
                minute,
            } => {
                let day = match weekday % 7 {
                    0 => "Sun",
                    1 => "Mon",
                    2 => "Tue",
                    3 => "Wed",
                    4 => "Thu",
                    5 => "Fri",
                    _ => "Sat",
                };
                format!("{day} {:02}:{:02}", hour % 24, minute % 60)
            }
            CronSchedule::CronExpr { expr } => format!("cron({})", expr.trim()),
        }
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            CronSchedule::EveryMinutes { minutes } => {
                if *minutes == 0 {
                    return Err(Error::Invalid("interval must be at least 1 minute".into()));
                }
                Ok(())
            }
            CronSchedule::Daily { hour, minute } => {
                if *hour > 23 || *minute > 59 {
                    return Err(Error::Invalid("hour must be 0..23 and minute 0..59".into()));
                }
                Ok(())
            }
            CronSchedule::Weekly {
                weekday,
                hour,
                minute,
            } => {
                if *weekday > 6 || *hour > 23 || *minute > 59 {
                    return Err(Error::Invalid("weekday 0..6, hour 0..23, minute 0..59".into()));
                }
                Ok(())
            }
            CronSchedule::CronExpr { expr } => validate_cron_expr(expr),
        }
    }

    /// True if this schedule should fire at `now_local`, given `last_run` (UTC).
    pub fn is_due(&self, now_local: DateTime<Local>, last_run: Option<DateTime<Utc>>) -> bool {
        let now_utc = now_local.with_timezone(&Utc);
        match self {
            CronSchedule::EveryMinutes { minutes } => {
                let interval_secs = ((*minutes).max(1) * 60) as i64;
                match last_run {
                    None => true,
                    Some(prev) => (now_utc - prev).num_seconds() >= interval_secs,
                }
            }
            CronSchedule::Daily { hour, minute } => {
                if now_local.hour() as u8 != *hour || now_local.minute() as u8 != *minute {
                    return false;
                }
                not_ran_this_minute(now_utc, last_run)
            }
            CronSchedule::Weekly {
                weekday,
                hour,
                minute,
            } => {
                let dow = now_local.weekday().num_days_from_sunday() as u8;
                if dow != (*weekday % 7)
                    || now_local.hour() as u8 != *hour
                    || now_local.minute() as u8 != *minute
                {
                    return false;
                }
                not_ran_this_minute(now_utc, last_run)
            }
            CronSchedule::CronExpr { expr } => {
                if !cron_expr_matches(expr, now_local) {
                    return false;
                }
                not_ran_this_minute(now_utc, last_run)
            }
        }
    }
}

fn not_ran_this_minute(now_utc: DateTime<Utc>, last_run: Option<DateTime<Utc>>) -> bool {
    match last_run {
        None => true,
        Some(prev) => (now_utc - prev).num_seconds() >= 60,
    }
}

/// Validate a standard 5-field POSIX cron expression: `min hour dom mon dow`.
pub fn validate_cron_expr(expr: &str) -> Result<()> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(Error::Invalid(
            "cron expression must have 5 space-separated fields: min hour dom mon dow".into(),
        ));
    }
    let bounds = [(0u32, 59u32), (0, 23), (1, 31), (1, 12), (0, 7)];
    for (field, (lo, hi)) in fields.iter().zip(bounds) {
        parse_cron_field(field, lo, hi)?;
    }
    Ok(())
}

/// Match a 5-field cron expression against a local `DateTime`.
pub fn cron_expr_matches(expr: &str, dt: DateTime<Local>) -> bool {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    let vals = [
        dt.minute(),
        dt.hour(),
        dt.day(),
        dt.month(),
        dt.weekday().num_days_from_sunday(),
    ];
    let bounds = [(0u32, 59u32), (0, 23), (1, 31), (1, 12), (0, 7)];
    for i in 0..5 {
        let Ok(set) = parse_cron_field(fields[i], bounds[i].0, bounds[i].1) else {
            return false;
        };
        let v = vals[i];
        let matched = if i == 4 && v == 0 {
            set.contains(&0) || set.contains(&7)
        } else {
            set.contains(&v)
        };
        if !matched {
            return false;
        }
    }
    true
}

fn parse_cron_field(field: &str, min: u32, max: u32) -> Result<Vec<u32>> {
    let mut vals = Vec::new();
    for part in field.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(Error::Invalid(format!("empty cron token in '{field}'")));
        }
        let (range_str, step) = if let Some((l, r)) = part.split_once('/') {
            let s: u32 = r
                .parse()
                .map_err(|_| Error::Invalid(format!("invalid cron step '{r}'")))?;
            if s == 0 {
                return Err(Error::Invalid("cron step cannot be 0".into()));
            }
            (l, s)
        } else {
            (part, 1u32)
        };

        let (start, end) = if range_str == "*" {
            (min, max)
        } else if let Some((a, b)) = range_str.split_once('-') {
            let a: u32 = a
                .parse()
                .map_err(|_| Error::Invalid(format!("invalid cron range '{range_str}'")))?;
            let b: u32 = b
                .parse()
                .map_err(|_| Error::Invalid(format!("invalid cron range '{range_str}'")))?;
            if a < min || b > max || a > b {
                return Err(Error::Invalid(format!(
                    "cron range '{range_str}' out of bounds ({min}..={max})"
                )));
            }
            (a, b)
        } else {
            let single: u32 = range_str
                .parse()
                .map_err(|_| Error::Invalid(format!("invalid cron value '{range_str}'")))?;
            if single < min || single > max {
                return Err(Error::Invalid(format!(
                    "cron value {single} out of bounds ({min}..={max})"
                )));
            }
            if part.contains('/') {
                (single, max)
            } else {
                (single, single)
            }
        };

        let mut cur = start;
        while cur <= end {
            vals.push(cur);
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    Ok(vals)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AutomationAction {
    Shell {
        command: String,
        #[serde(default)]
        cwd: String,
    },
    Prompt {
        prompt: String,
        #[serde(default)]
        model_id: String,
        #[serde(default)]
        blank_slate: bool,
    },
}

impl AutomationAction {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            AutomationAction::Shell { .. } => "Shell",
            AutomationAction::Prompt { .. } => "AI Prompt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRunLog {
    pub timestamp: DateTime<Utc>,
    pub ok: bool,
    pub duration_ms: u64,
    pub output: String,
    #[serde(default)]
    pub notified_channel: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationJob {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub schedule: CronSchedule,
    pub action: AutomationAction,
    /// Optional channel target (`telegram`, `mattermost:agents`, `whatsapp`, `email`, `webhook:<id>`).
    #[serde(default)]
    pub notify_channel: String,
    #[serde(default)]
    pub last_run_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_ok: Option<bool>,
    #[serde(default)]
    pub run_count: u64,
    #[serde(default)]
    pub history: Vec<AutomationRunLog>,
}

fn default_true() -> bool {
    true
}

impl AutomationJob {
    pub fn record_run(&mut self, log: AutomationRunLog) {
        self.last_run_at = Some(log.timestamp);
        self.last_ok = Some(log.ok);
        self.run_count = self.run_count.saturating_add(1);
        self.history.insert(0, log);
        if self.history.len() > MAX_HISTORY_ENTRIES {
            self.history.truncate(MAX_HISTORY_ENTRIES);
        }
    }

    pub fn new_shell(id: impl Into<String>, name: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            enabled: false,
            schedule: CronSchedule::EveryMinutes { minutes: 30 },
            action: AutomationAction::Shell {
                command: command.into(),
                cwd: String::new(),
            },
            notify_channel: String::new(),
            last_run_at: None,
            last_ok: None,
            run_count: 0,
            history: Vec::new(),
        }
    }

    pub fn new_prompt(id: impl Into<String>, name: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            enabled: false,
            schedule: CronSchedule::Daily { hour: 9, minute: 0 },
            action: AutomationAction::Prompt {
                prompt: prompt.into(),
                model_id: String::new(),
                blank_slate: false,
            },
            notify_channel: String::new(),
            last_run_at: None,
            last_ok: None,
            run_count: 0,
            history: Vec::new(),
        }
    }
}

pub fn automations_path() -> Result<PathBuf> {
    if let Ok(override_path) = std::env::var("AURA_AUTOMATIONS_PATH") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    Ok(crate::config::config_dir().join("automations.json"))
}

pub fn load_jobs() -> Vec<AutomationJob> {
    let Ok(path) = automations_path() else {
        return Vec::new();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_jobs(jobs: &[AutomationJob]) -> Result<()> {
    let path = automations_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(jobs)
        .map_err(|e| Error::Invalid(format!("serialize automations: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Outcome returned when a job finishes executing asynchronously.
#[derive(Debug, Clone)]
pub struct AutomationRunOutcome {
    pub job_id: String,
    pub log: AutomationRunLog,
}

/// Execute one automation job asynchronously and optionally notify its channel.
pub async fn execute_job(
    http: reqwest::Client,
    job: AutomationJob,
    target: ExecutionTargetKind,
    default_cwd: PathBuf,
    default_model_id: String,
    fallback_api_key: Option<String>,
) -> AutomationRunOutcome {
    let start = Instant::now();
    let result: Result<String> = match &job.action {
        AutomationAction::Shell { command, cwd } => {
            if command.trim().is_empty() {
                Err(Error::Invalid("Shell automation has an empty command".into()))
            } else {
                let eff_cwd = if cwd.trim().is_empty() {
                    default_cwd
                } else {
                    PathBuf::from(cwd.trim())
                };
                let args = serde_json::json!({ "command": command }).to_string();
                BuiltinTool::Shell
                    .run_on_target(&args, &eff_cwd, &target)
                    .await
            }
        }
        AutomationAction::Prompt {
            prompt,
            model_id,
            blank_slate: _,
        } => {
            if prompt.trim().is_empty() {
                Err(Error::Invalid("AI Prompt automation has an empty prompt".into()))
            } else {
                let chosen = if !model_id.trim().is_empty() {
                    model_id.trim().to_string()
                } else {
                    default_model_id
                };
                let key = crate::provider::get_api_key_for_model(&chosen)
                    .or(fallback_api_key)
                    .ok_or_else(|| Error::Invalid(format!("no API key configured for {chosen}")));
                match key {
                    Err(e) => Err(e),
                    Ok(api_key) => {
                        let base_url = crate::provider::base_url_for(&chosen);
                        let opts = ChatOptions {
                            model: None,
                            model_name: Some(chosen),
                            base_url,
                            ..Default::default()
                        };
                        let messages = vec![
                            Message::system(
                                "You are running as a scheduled Aura Harness automation. Return a concise, factual report.",
                            ),
                            Message::user(prompt.trim()),
                        ];
                        let mut rx = stream_chat(http.clone(), &api_key, messages, opts);
                        let mut answer = String::new();
                        let mut err = None;
                        while let Some(item) = rx.recv().await {
                            match item {
                                Ok(StreamEvent::Content(c)) => answer.push_str(&c),
                                Ok(_) => {}
                                Err(e) => {
                                    err = Some(e);
                                    break;
                                }
                            }
                        }
                        if let Some(e) = err {
                            Err(e)
                        } else if answer.trim().is_empty() {
                            Ok("[completed with empty response]".into())
                        } else {
                            Ok(answer.trim().to_string())
                        }
                    }
                }
            }
        }
    };

    let duration_ms = start.elapsed().as_millis() as u64;
    let (ok, output) = match result {
        Ok(out) => (true, truncate_log(&out, 4000)),
        Err(e) => (false, e.to_string()),
    };

    let mut notified_channel = None;
    let chan = job.notify_channel.trim();
    if !chan.is_empty() {
        let status_word = if ok { "OK" } else { "FAILED" };
        let body = format!(
            "[Aura Automation: {} — {} ({} ms)]\n{}",
            job.name,
            status_word,
            duration_ms,
            truncate_log(&output, 1600)
        );
        match crate::channels::send_channel_spec(chan, &format!("Aura Cron: {}", job.name), &body)
            .await
        {
            Ok(info) => notified_channel = Some(info),
            Err(e) => notified_channel = Some(format!("notify failed: {e}")),
        }
    }

    AutomationRunOutcome {
        job_id: job.id,
        log: AutomationRunLog {
            timestamp: Utc::now(),
            ok,
            duration_ms,
            output,
            notified_channel,
        },
    }
}

fn truncate_log(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("\n…[truncated]");
        out
    }
}

pub fn has_any_due<'a>(
    jobs: &'a [AutomationJob],
    now_local: DateTime<Local>,
) -> Vec<&'a AutomationJob> {
    jobs.iter()
        .filter(|j| j.enabled && j.schedule.is_due(now_local, j.last_run_at))
        .collect()
}

/// Resolve an optional working directory string against fallback.
pub fn resolve_job_cwd(cwd: &str, fallback: &Path) -> PathBuf {
    if cwd.trim().is_empty() {
        fallback.to_path_buf()
    } else {
        PathBuf::from(cwd.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cron_expression_matcher_handles_steps_ranges_and_lists() {
        assert!(validate_cron_expr("*/15 9-17 * * 1-5").is_ok());
        assert!(validate_cron_expr("0 0 1,15 * 0").is_ok());
        assert!(validate_cron_expr("61 * * * *").is_err());
        assert!(validate_cron_expr("* * *").is_err());

        // Monday 2026-12-07 09:30 local
        let dt = Local.with_ymd_and_hms(2026, 12, 7, 9, 30, 0).unwrap();
        assert!(cron_expr_matches("*/15 9-17 * * 1-5", dt));
        assert!(cron_expr_matches("30 9 * * 1", dt));
        assert!(!cron_expr_matches("0 9 * * 1", dt));
        assert!(!cron_expr_matches("30 9 * * 0", dt));
    }

    #[test]
    fn schedule_is_due_avoids_double_fire_same_minute() {
        let dt = Local.with_ymd_and_hms(2026, 12, 7, 9, 0, 10).unwrap();
        let daily = CronSchedule::Daily { hour: 9, minute: 0 };
        assert!(daily.is_due(dt, None));

        let just_ran = dt.with_timezone(&Utc) - chrono::Duration::seconds(15);
        assert!(!daily.is_due(dt, Some(just_ran)));

        let yesterday = dt.with_timezone(&Utc) - chrono::Duration::hours(24);
        assert!(daily.is_due(dt, Some(yesterday)));

        let every10 = CronSchedule::EveryMinutes { minutes: 10 };
        assert!(!every10.is_due(dt, Some(dt.with_timezone(&Utc) - chrono::Duration::minutes(5))));
        assert!(every10.is_due(dt, Some(dt.with_timezone(&Utc) - chrono::Duration::minutes(11))));
    }

    #[test]
    fn automations_store_roundtrip_isolated() {
        let _lock = crate::env_lock::guard();
        let file = std::env::temp_dir().join(format!("aura-cron-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        std::env::set_var("AURA_AUTOMATIONS_PATH", &file);

        let mut job = AutomationJob::new_shell("j1", "Disk check", "df -h");
        job.enabled = true;
        job.notify_channel = "mattermost:agents".into();
        save_jobs(&[job.clone()]).unwrap();

        let loaded = load_jobs();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "j1");
        assert_eq!(loaded[0].notify_channel, "mattermost:agents");

        std::env::remove_var("AURA_AUTOMATIONS_PATH");
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn execute_shell_job_captures_output_and_duration() {
        let job = AutomationJob::new_shell("j-echo", "Echo test", "echo aura-cron-ok");
        let outcome = execute_job(
            reqwest::Client::new(),
            job,
            ExecutionTargetKind::Local,
            std::env::temp_dir(),
            "deepseek-flash".into(),
            None,
        )
        .await;
        assert_eq!(outcome.job_id, "j-echo");
        assert!(outcome.log.ok);
        assert!(outcome.log.output.contains("aura-cron-ok"));
    }
}
