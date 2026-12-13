//! Unified Channels Hub — discovers and connects to real `~/.aura/` messaging
//! channels (Telegram, WhatsApp bridge, Mattermost, Email SMTP, and Discord /
//! custom webhooks) without exposing raw secrets in UI state.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const CHANNEL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChannelKind {
    Telegram,
    WhatsApp,
    Mattermost,
    Email,
    Webhook,
}

impl ChannelKind {
    pub fn label(self) -> &'static str {
        match self {
            ChannelKind::Telegram => "Telegram",
            ChannelKind::WhatsApp => "WhatsApp",
            ChannelKind::Mattermost => "Mattermost",
            ChannelKind::Email => "Email (SMTP)",
            ChannelKind::Webhook => "Discord / Webhook",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            ChannelKind::Telegram => "TG",
            ChannelKind::WhatsApp => "WA",
            ChannelKind::Mattermost => "MM",
            ChannelKind::Email => "SMTP",
            ChannelKind::Webhook => "HOOK",
        }
    }
}

/// Safe UI-facing summary of a channel — NEVER contains raw tokens or passwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSummary {
    pub id: String,
    pub kind: ChannelKind,
    pub name: String,
    pub configured: bool,
    pub config_source: String,
    pub detail: String,
    pub default_target: String,
    pub targets: Vec<String>,
}

/// User-added Discord / Slack / custom JSON webhooks persisted in `<config_dir>/webhooks.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookChannel {
    pub id: String,
    pub name: String,
    pub url: String,
    /// `"discord"` (`{"content": ...}`), `"slack"` (`{"text": ...}`), or `"generic"`.
    #[serde(default = "default_webhook_format")]
    pub format: String,
}

fn default_webhook_format() -> String {
    "discord".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelProbeResult {
    pub channel_id: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSendResult {
    pub channel_id: String,
    pub ok: bool,
    pub summary: String,
}

pub fn aura_home_dir() -> PathBuf {
    if let Ok(v) = std::env::var("AURA_HOME") {
        if !v.trim().is_empty() {
            return PathBuf::from(v.trim());
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".aura");
    }
    PathBuf::from(".aura")
}

pub fn webhooks_path() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("AURA_WEBHOOKS_PATH") {
        if !v.trim().is_empty() {
            return Ok(PathBuf::from(v.trim()));
        }
    }
    Ok(crate::config::config_dir().join("webhooks.json"))
}

pub fn load_webhooks() -> Vec<WebhookChannel> {
    let Ok(p) = webhooks_path() else {
        return Vec::new();
    };
    let Ok(raw) = std::fs::read_to_string(p) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_webhooks(hooks: &[WebhookChannel]) -> Result<()> {
    let p = webhooks_path()?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(hooks)
        .map_err(|e| Error::Invalid(format!("serialize webhooks: {e}")))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

fn read_json_file(path: &PathBuf) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Discover all channels configured in `~/.aura/` plus custom webhooks.
/// Secrets are checked for presence only and never returned in `ChannelSummary`.
pub fn discover_channels() -> Vec<ChannelSummary> {
    let aura = aura_home_dir();
    let mut out = Vec::new();

    // 1. Telegram (~/.aura/telegram.json)
    let tg_path = aura.join("telegram.json");
    if let Some(v) = read_json_file(&tg_path) {
        let has_token = v
            .get("bot_token")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let default_chat = v
            .get("default_chat_id")
            .map(|c| match c {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        let model = v.get("model").and_then(Value::as_str).unwrap_or("default");
        let detail = if has_token {
            format!(
                "Bot token present · chat {} · model {}",
                if default_chat.is_empty() {
                    "(unset)"
                } else {
                    &default_chat
                },
                model
            )
        } else {
            "telegram.json missing bot_token".into()
        };
        out.push(ChannelSummary {
            id: "telegram".into(),
            kind: ChannelKind::Telegram,
            name: "Telegram Bot".into(),
            configured: has_token,
            config_source: "~/.aura/telegram.json".into(),
            detail,
            default_target: default_chat.clone(),
            targets: if default_chat.is_empty() {
                vec![]
            } else {
                vec![default_chat]
            },
        });
    } else {
        out.push(ChannelSummary {
            id: "telegram".into(),
            kind: ChannelKind::Telegram,
            name: "Telegram Bot".into(),
            configured: false,
            config_source: "~/.aura/telegram.json".into(),
            detail: "Not configured (add ~/.aura/telegram.json with bot_token & default_chat_id)"
                .into(),
            default_target: String::new(),
            targets: vec![],
        });
    }

    // 2. Mattermost (~/.aura/mattermost.json)
    let mm_path = aura.join("mattermost.json");
    if let Some(v) = read_json_file(&mm_path) {
        let base_url = v
            .get("url")
            .or_else(|| v.get("https_url"))
            .or_else(|| v.get("tailscale_url"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let has_bot = v
            .get("bots")
            .and_then(|b| b.get("aura").or_else(|| b.get("agy")))
            .and_then(|b| b.get("token"))
            .and_then(Value::as_str)
            .is_some_and(|t| !t.trim().is_empty());
        let mut chans: Vec<String> = v
            .get("channels")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        chans.sort();
        let default_ch = if chans.iter().any(|c| c == "agents") {
            "agents".to_string()
        } else {
            chans.first().cloned().unwrap_or_default()
        };
        let detail = if has_bot && !base_url.is_empty() {
            format!("{} · {} channels ({})", base_url, chans.len(), chans.join(", "))
        } else {
            "mattermost.json missing url or bot token".into()
        };
        out.push(ChannelSummary {
            id: "mattermost".into(),
            kind: ChannelKind::Mattermost,
            name: "Mattermost".into(),
            configured: has_bot && !base_url.is_empty(),
            config_source: "~/.aura/mattermost.json".into(),
            detail,
            default_target: default_ch,
            targets: chans,
        });
    } else {
        out.push(ChannelSummary {
            id: "mattermost".into(),
            kind: ChannelKind::Mattermost,
            name: "Mattermost".into(),
            configured: false,
            config_source: "~/.aura/mattermost.json".into(),
            detail: "Not configured (~/.aura/mattermost.json)".into(),
            default_target: String::new(),
            targets: vec![],
        });
    }

    // 3. WhatsApp Bridge (~/.aura/wa-bridge.json + ~/.aura/wa-contacts.json)
    let wa_path = aura.join("wa-bridge.json");
    if let Some(v) = read_json_file(&wa_path) {
        let port = v.get("port").and_then(Value::as_u64).unwrap_or(0);
        let pid = v.get("pid").and_then(Value::as_u64).unwrap_or(0);
        let contacts: Vec<String> = read_json_file(&aura.join("wa-contacts.json"))
            .and_then(|c| c.as_object().map(|m| m.keys().cloned().collect()))
            .unwrap_or_default();
        let default_target = contacts.first().cloned().unwrap_or_default();
        out.push(ChannelSummary {
            id: "whatsapp".into(),
            kind: ChannelKind::WhatsApp,
            name: "WhatsApp Bridge".into(),
            configured: port > 0,
            config_source: "~/.aura/wa-bridge.json".into(),
            detail: format!(
                "Local bridge 127.0.0.1:{port} (pid {pid}) · {} saved contacts",
                contacts.len()
            ),
            default_target,
            targets: contacts,
        });
    } else {
        out.push(ChannelSummary {
            id: "whatsapp".into(),
            kind: ChannelKind::WhatsApp,
            name: "WhatsApp Bridge".into(),
            configured: false,
            config_source: "~/.aura/wa-bridge.json".into(),
            detail: "Bridge not running (~/.aura/wa-bridge.json)".into(),
            default_target: String::new(),
            targets: vec![],
        });
    }

    // 4. Email SMTP (~/.aura/email.json)
    let email_path = aura.join("email.json");
    if let Some(v) = read_json_file(&email_path) {
        let host = v.get("smtp_host").and_then(Value::as_str).unwrap_or("");
        let port = v.get("smtp_port").and_then(Value::as_u64).unwrap_or(587);
        let from = v
            .get("from")
            .or_else(|| v.get("smtp_user"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut accounts: Vec<String> = v
            .get("accounts")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        accounts.sort();
        let def_acct = v
            .get("default_account")
            .and_then(Value::as_str)
            .unwrap_or("");
        let has_creds = !host.is_empty()
            || accounts.iter().next().is_some();
        out.push(ChannelSummary {
            id: "email".into(),
            kind: ChannelKind::Email,
            name: "Email (SMTP)".into(),
            configured: has_creds,
            config_source: "~/.aura/email.json".into(),
            detail: format!(
                "{}:{} · {} ({} accounts)",
                if host.is_empty() { "smtp.gmail.com" } else { host },
                port,
                if !from.is_empty() { from } else { def_acct },
                accounts.len().max(1)
            ),
            default_target: from.to_string(),
            targets: accounts,
        });
    } else {
        out.push(ChannelSummary {
            id: "email".into(),
            kind: ChannelKind::Email,
            name: "Email (SMTP)".into(),
            configured: false,
            config_source: "~/.aura/email.json".into(),
            detail: "Not configured (~/.aura/email.json)".into(),
            default_target: String::new(),
            targets: vec![],
        });
    }

    // 5. Custom Discord / Slack / JSON webhooks
    for hook in load_webhooks() {
        let masked_host = mask_webhook_url(&hook.url);
        out.push(ChannelSummary {
            id: format!("webhook:{}", hook.id),
            kind: ChannelKind::Webhook,
            name: hook.name,
            configured: !hook.url.trim().is_empty(),
            config_source: "webhooks.json".into(),
            detail: format!("{} · {}", hook.format.to_uppercase(), masked_host),
            default_target: String::new(),
            targets: vec![],
        });
    }

    out
}

fn mask_webhook_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(pos) = trimmed.find("://") {
        let rest = &trimmed[pos + 3..];
        let host = rest.split('/').next().unwrap_or(rest);
        format!("{host}/•••")
    } else if trimmed.is_empty() {
        "(unset)".into()
    } else {
        "configured".into()
    }
}

/// Probe live health of a channel by id (`telegram`, `mattermost`, `whatsapp`, `email`, `webhook:<id>`).
pub async fn probe_channel(channel_id: &str) -> ChannelProbeResult {
    let start = Instant::now();
    let aura = aura_home_dir();
    let client = reqwest::Client::builder()
        .timeout(CHANNEL_TIMEOUT)
        .danger_accept_invalid_certs(true)
        .build();
    let Ok(client) = client else {
        return ChannelProbeResult {
            channel_id: channel_id.into(),
            ok: false,
            latency_ms: 0,
            summary: "failed to initialize HTTP client".into(),
        };
    };

    let res: Result<String> = match channel_id {
        "telegram" => match read_json_file(&aura.join("telegram.json")) {
            None => Err(Error::Invalid("~/.aura/telegram.json not found".into())),
            Some(v) => {
                let tok = v.get("bot_token").and_then(Value::as_str).unwrap_or("").trim();
                if tok.is_empty() {
                    Err(Error::Invalid("bot_token is empty".into()))
                } else {
                    let url = format!("https://api.telegram.org/bot{tok}/getMe");
                    match client.get(&url).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            let body: Value = resp.json().await.unwrap_or(Value::Null);
                            let uname = body
                                .pointer("/result/username")
                                .and_then(Value::as_str)
                                .unwrap_or("bot");
                            Ok(format!("Online · @{uname}"))
                        }
                        Ok(resp) => Err(Error::Invalid(format!(
                            "Telegram API HTTP {}",
                            resp.status().as_u16()
                        ))),
                        Err(e) => Err(Error::Invalid(format!("Telegram unreachable: {e}"))),
                    }
                }
            }
        },
        "mattermost" => match read_json_file(&aura.join("mattermost.json")) {
            None => Err(Error::Invalid("~/.aura/mattermost.json not found".into())),
            Some(v) => {
                let base = v
                    .get("url")
                    .or_else(|| v.get("https_url"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .trim_end_matches('/');
                if base.is_empty() {
                    Err(Error::Invalid("mattermost url is empty".into()))
                } else {
                    let url = format!("{base}/api/v4/system/ping");
                    match client.get(&url).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            Ok(format!("Online · {base}"))
                        }
                        Ok(resp) => Err(Error::Invalid(format!(
                            "Mattermost HTTP {} at {base}",
                            resp.status().as_u16()
                        ))),
                        Err(e) => Err(Error::Invalid(format!("Mattermost unreachable: {e}"))),
                    }
                }
            }
        },
        "whatsapp" => match read_json_file(&aura.join("wa-bridge.json")) {
            None => Err(Error::Invalid("~/.aura/wa-bridge.json not found".into())),
            Some(v) => {
                let port = v.get("port").and_then(Value::as_u64).unwrap_or(0);
                if port == 0 {
                    Err(Error::Invalid("wa-bridge port unset".into()))
                } else {
                    let urls = [
                        format!("http://127.0.0.1:{port}/status"),
                        format!("http://127.0.0.1:{port}/health"),
                        format!("http://127.0.0.1:{port}/"),
                    ];
                    let mut ok_msg = None;
                    let mut last_err = String::from("bridge unreachable");
                    for u in urls {
                        match client.get(&u).send().await {
                            Ok(r) if r.status().is_success() => {
                                ok_msg = Some(format!("Bridge online · 127.0.0.1:{port}"));
                                break;
                            }
                            Ok(r) => last_err = format!("HTTP {} on :{port}", r.status().as_u16()),
                            Err(e) => last_err = e.to_string(),
                        }
                    }
                    ok_msg.ok_or_else(|| Error::Invalid(last_err))
                }
            }
        },
        "email" => match read_json_file(&aura.join("email.json")) {
            None => Err(Error::Invalid("~/.aura/email.json not found".into())),
            Some(v) => {
                let host = v
                    .get("smtp_host")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("smtp.gmail.com");
                let port = v.get("smtp_port").and_then(Value::as_u64).unwrap_or(587) as u16;
                let addr = format!("{host}:{port}");
                match tokio::time::timeout(CHANNEL_TIMEOUT, tokio::net::TcpStream::connect(&addr))
                    .await
                {
                    Ok(Ok(_)) => Ok(format!("SMTP reachable · {addr}")),
                    Ok(Err(e)) => Err(Error::Invalid(format!("SMTP {addr}: {e}"))),
                    Err(_) => Err(Error::Invalid(format!("SMTP {addr} timed out"))),
                }
            }
        },
        other if other.starts_with("webhook:") => {
            let id = other.trim_start_matches("webhook:");
            let hooks = load_webhooks();
            match hooks.into_iter().find(|h| h.id == id) {
                None => Err(Error::Invalid(format!("webhook '{id}' not found"))),
                Some(h) if h.url.trim().is_empty() => Err(Error::Invalid("webhook URL empty".into())),
                Some(h) => {
                    if h.url.starts_with("https://") || h.url.starts_with("http://") {
                        Ok(format!("Webhook configured ({})", mask_webhook_url(&h.url)))
                    } else {
                        Err(Error::Invalid("webhook URL must start with http:// or https://".into()))
                    }
                }
            }
        }
        other => Err(Error::Invalid(format!("unknown channel '{other}'"))),
    };

    let latency_ms = start.elapsed().as_millis() as u64;
    match res {
        Ok(summary) => ChannelProbeResult {
            channel_id: channel_id.into(),
            ok: true,
            latency_ms,
            summary,
        },
        Err(e) => ChannelProbeResult {
            channel_id: channel_id.into(),
            ok: false,
            latency_ms,
            summary: e.to_string(),
        },
    }
}

/// Dispatch using a shorthand spec such as `"telegram"`, `"mattermost:agents"`, `"email:you@x.com"`, or `"webhook:alerts"`.
pub async fn send_channel_spec(spec: &str, subject: &str, body: &str) -> Result<String> {
    let s = spec.trim();
    if s.starts_with("webhook:") {
        return send_channel_message(s, "", subject, body).await;
    }
    if let Some((chan, target)) = s.split_once(':') {
        send_channel_message(chan.trim(), target.trim(), subject, body).await
    } else {
        send_channel_message(s, "", subject, body).await
    }
}

/// Send a live message through any configured Aura channel.
pub async fn send_channel_message(
    channel_id: &str,
    target_override: &str,
    subject: &str,
    body: &str,
) -> Result<String> {
    let text = body.trim();
    if text.is_empty() {
        return Err(Error::Invalid("message body is empty".into()));
    }
    let aura = aura_home_dir();
    let client = reqwest::Client::builder()
        .timeout(CHANNEL_TIMEOUT)
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|e| Error::Invalid(format!("http client: {e}")))?;

    match channel_id {
        "telegram" => {
            let v = read_json_file(&aura.join("telegram.json"))
                .ok_or_else(|| Error::Invalid("~/.aura/telegram.json not found".into()))?;
            let tok = v
                .get("bot_token")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if tok.is_empty() {
                return Err(Error::Invalid("Telegram bot_token is empty".into()));
            }
            let chat_id = if !target_override.trim().is_empty() {
                target_override.trim().to_string()
            } else {
                v.get("default_chat_id")
                    .map(|c| match c {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => String::new(),
                    })
                    .unwrap_or_default()
            };
            if chat_id.is_empty() {
                return Err(Error::Invalid("no Telegram chat_id configured".into()));
            }
            let url = format!("https://api.telegram.org/bot{tok}/sendMessage");
            let resp = client
                .post(&url)
                .json(&serde_json::json!({
                    "chat_id": chat_id,
                    "text": text,
                }))
                .send()
                .await
                .map_err(|e| Error::Invalid(format!("Telegram send failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(Error::Invalid(format!(
                    "Telegram HTTP {}",
                    resp.status().as_u16()
                )));
            }
            Ok(format!("Sent to Telegram chat {chat_id}"))
        }
        "mattermost" => {
            let v = read_json_file(&aura.join("mattermost.json"))
                .ok_or_else(|| Error::Invalid("~/.aura/mattermost.json not found".into()))?;
            let base = v
                .get("url")
                .or_else(|| v.get("https_url"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .trim_end_matches('/');
            let token = v
                .get("bots")
                .and_then(|b| b.get("aura").or_else(|| b.get("agy")))
                .and_then(|b| b.get("token"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if base.is_empty() || token.is_empty() {
                return Err(Error::Invalid("Mattermost url or bot token missing".into()));
            }
            let ch_name = if !target_override.trim().is_empty() {
                target_override.trim()
            } else {
                "agents"
            };
            let channel_id_val = v
                .get("channels")
                .and_then(|c| c.get(ch_name))
                .and_then(Value::as_str)
                .unwrap_or(ch_name);
            let url = format!("{base}/api/v4/posts");
            let resp = client
                .post(&url)
                .bearer_auth(token)
                .json(&serde_json::json!({
                    "channel_id": channel_id_val,
                    "message": text,
                }))
                .send()
                .await
                .map_err(|e| Error::Invalid(format!("Mattermost post failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(Error::Invalid(format!(
                    "Mattermost HTTP {}",
                    resp.status().as_u16()
                )));
            }
            Ok(format!("Posted to Mattermost #{ch_name}"))
        }
        "whatsapp" => {
            let v = read_json_file(&aura.join("wa-bridge.json"))
                .ok_or_else(|| Error::Invalid("~/.aura/wa-bridge.json not found".into()))?;
            let port = v.get("port").and_then(Value::as_u64).unwrap_or(0);
            if port == 0 {
                return Err(Error::Invalid("WhatsApp bridge port unset".into()));
            }
            let to = target_override.trim();
            if to.is_empty() {
                return Err(Error::Invalid(
                    "specify a WhatsApp contact/number in Target".into(),
                ));
            }
            let url = format!("http://127.0.0.1:{port}/send");
            let resp = client
                .post(&url)
                .json(&serde_json::json!({ "to": to, "text": text, "message": text }))
                .send()
                .await
                .map_err(|e| Error::Invalid(format!("WhatsApp bridge send failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(Error::Invalid(format!(
                    "WhatsApp bridge HTTP {}",
                    resp.status().as_u16()
                )));
            }
            Ok(format!("Sent via WhatsApp bridge to {to}"))
        }
        "email" => {
            let email_path = aura.join("email.json");
            if !email_path.is_file() {
                return Err(Error::Invalid("~/.aura/email.json not found".into()));
            }
            let payload = serde_json::json!({
                "config_path": email_path.to_string_lossy(),
                "to": target_override.trim(),
                "subject": if subject.trim().is_empty() { "Aura Harness Dispatch" } else { subject.trim() },
                "body": text,
            })
            .to_string();
            let py = r#"
import json, smtplib, sys
from email.message import EmailMessage
req = json.load(sys.stdin)
cfg = json.load(open(req["config_path"], encoding="utf-8"))
host = cfg.get("smtp_host") or "smtp.gmail.com"
port = int(cfg.get("smtp_port") or 587)
user = cfg.get("smtp_user") or cfg.get("from") or ""
pwd = cfg.get("smtp_pass") or ""
sender = cfg.get("from") or user
to = req["to"] or sender
if not (user and pwd and to):
    raise SystemExit("email.json missing smtp_user/smtp_pass or recipient")
msg = EmailMessage()
msg["From"] = sender
msg["To"] = to
msg["Subject"] = req["subject"]
msg.set_content(req["body"])
with smtplib.SMTP(host, port, timeout=10) as s:
    s.starttls()
    s.login(user, pwd)
    s.send_message(msg)
print(f"Sent email to {to}")
"#;
            use tokio::io::AsyncWriteExt;
            let mut child = tokio::process::Command::new("python3")
                .args(["-c", py])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| Error::Invalid(format!("python3 smtp helper: {e}")))?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(payload.as_bytes()).await;
            }
            let out = tokio::time::timeout(CHANNEL_TIMEOUT, child.wait_with_output())
                .await
                .map_err(|_| Error::Invalid("SMTP send timed out".into()))?
                .map_err(|e| Error::Invalid(format!("SMTP send: {e}")))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(Error::Invalid(if err.is_empty() {
                    "SMTP send failed".into()
                } else {
                    err
                }));
            }
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        }
        other if other.starts_with("webhook:") => {
            let id = other.trim_start_matches("webhook:");
            let hook = load_webhooks()
                .into_iter()
                .find(|h| h.id == id)
                .ok_or_else(|| Error::Invalid(format!("webhook '{id}' not found")))?;
            let payload = match hook.format.to_ascii_lowercase().as_str() {
                "slack" => serde_json::json!({ "text": text }),
                _ => serde_json::json!({ "content": text }),
            };
            let resp = client
                .post(hook.url.trim())
                .json(&payload)
                .send()
                .await
                .map_err(|e| Error::Invalid(format!("Webhook POST failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(Error::Invalid(format!(
                    "Webhook HTTP {}",
                    resp.status().as_u16()
                )));
            }
            Ok(format!("Dispatched to webhook {}", hook.name))
        }
        other => Err(Error::Invalid(format!("unknown channel '{other}'"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_channels_from_isolated_aura_home_without_leaking_secrets() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-channels-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(
            dir.join("telegram.json"),
            r#"{"bot_token":"SUPER_SECRET_TG_TOKEN_999","default_chat_id":"12345","model":"deepseek"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("mattermost.json"),
            r#"{"url":"http://127.0.0.1:8065","bots":{"aura":{"token":"MM_SECRET_XYZ"}},"channels":{"agents":"ch1","town-square":"ch2"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("email.json"),
            r#"{"smtp_host":"smtp.gmail.com","smtp_port":587,"from":"me@example.com","smtp_pass":"APP_PASS_SECRET","accounts":{"main":{}}}"#,
        )
        .unwrap();

        let hooks_file = dir.join("webhooks.json");
        std::env::set_var("AURA_HOME", &dir);
        std::env::set_var("AURA_WEBHOOKS_PATH", &hooks_file);

        save_webhooks(&[WebhookChannel {
            id: "discord-ops".into(),
            name: "Discord Ops".into(),
            url: "https://discord.com/api/webhooks/12345/SECRET_HOOK_TOKEN".into(),
            format: "discord".into(),
        }])
        .unwrap();

        let list = discover_channels();
        assert_eq!(list.len(), 5);

        let serialized = format!("{list:?}");
        assert!(!serialized.contains("SUPER_SECRET_TG_TOKEN_999"));
        assert!(!serialized.contains("MM_SECRET_XYZ"));
        assert!(!serialized.contains("APP_PASS_SECRET"));
        assert!(!serialized.contains("SECRET_HOOK_TOKEN"));

        let tg = list.iter().find(|c| c.id == "telegram").unwrap();
        assert!(tg.configured);
        assert_eq!(tg.default_target, "12345");

        let mm = list.iter().find(|c| c.id == "mattermost").unwrap();
        assert!(mm.configured);
        assert_eq!(mm.default_target, "agents");

        std::env::remove_var("AURA_HOME");
        std::env::remove_var("AURA_WEBHOOKS_PATH");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
