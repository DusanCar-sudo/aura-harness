//! DeepSeek chat-completions client (OpenAI-compatible) with SSE streaming.

use std::time::Duration;

use crate::provider::TransportClass;
use crate::error::{Error, Result};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::time::timeout;

pub const API_BASE: &str = "https://api.deepseek.com";

/// Max silence between SSE chunks before the stream is declared dead.
/// Generous: reasoning models pause between tokens, but servers send
/// keepalives well inside this window.
pub(crate) const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Model {
    #[serde(rename = "deepseek-flash")]
    Flash,
    #[serde(rename = "deepseek-v4-pro")]
    V4Pro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasoningEffort {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "low")]
    Low,
    #[serde(rename = "high")]
    High,
    #[serde(rename = "max")]
    Max,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    /// Position while streaming deltas arrive. Local bookkeeping only — the
    /// API rejects unknown members on tool calls.
    #[serde(default, skip_serializing)]
    pub index: usize,
    /// Always `"function"`. Required by the API on every assistant tool call.
    #[serde(rename = "type", default = "tool_kind")]
    pub kind: String,
    pub function: FunctionCall,
    /// Gemini 2.5/3 thoughtSignature preserved across turns (stripped by OpenAI
    /// wire serializer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
}

/// The only tool-call kind the API accepts today.
pub fn tool_kind() -> String {
    "function".to_string()
}

impl ToolCall {
    pub fn new(
        id: impl Into<String>,
        index: usize,
        name: impl Into<String>,
        arguments: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            index,
            kind: tool_kind(),
            function: FunctionCall {
                name: name.into(),
                arguments: arguments.into(),
            },
            thought_signature: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

/// One image attached to a user turn, already base64-encoded.
///
/// The wire shape differs per provider (OpenAI `image_url`, Anthropic `image`
/// source, Gemini `inlineData`), so the transports translate it themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImagePart {
    /// e.g. `image/png`
    pub mime: String,
    /// Standard base64, no data-URI prefix.
    pub data: String,
}

impl ImagePart {
    /// `data:image/png;base64,…` — the OpenAI-compatible shape.
    pub fn data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}

/// One message in a conversation, on our side and on the wire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String, // system | user | assistant | tool
    #[serde(default)]
    pub content: String,
    /// Images attached to a user turn. Kept out of the OpenAI-compatible
    /// `messages` serialization — [`wire_message`] expands them into a
    /// content-part array instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImagePart>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning_content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Session-local timestamp (not sent to the API).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<chrono::DateTime<chrono::Utc>>,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            images: Vec::new(),
            reasoning_content: String::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            ts: Some(chrono::Utc::now()),
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        let mut m = Self::user(content);
        m.role = "system".into();
        m
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        let mut m = Self::user(content);
        m.role = "tool".into();
        m.tool_call_id = Some(tool_call_id.into());
        m
    }

    /// Copy with display-only fields stripped for the wire: the API rejects
    /// echoed reasoning and has no use for our session-local timestamp.
    pub fn to_api(&self) -> Self {
        Self {
            reasoning_content: String::new(),
            ts: None,
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// JSON Schema object for `parameters`.
    pub parameters: Value,
}

/// Coerce a provider-supplied schema into strict OpenAI / Moonshot / Anthropic
/// compatible JSON Schema.
///
/// Strict validators (notably Moonshot/Kimi, often hit directly or via
/// `openrouter/free`) reject:
/// - non-object root schemas or roots missing `type: "object"` / `properties`
/// - Draft-07 tuple `items: [{...}, {...}]` arrays ("items must be an object")
/// - Draft 2020-12 `prefixItems` + `items: false` booleans
/// - boolean subschemas (`true` / `false`) inside `properties` or combinators
pub fn normalize_parameters(value: Value) -> Value {
    match sanitize_schema_node(value) {
        Value::Object(mut map) => {
            map.entry("type")
                .or_insert_with(|| Value::String("object".into()));
            map.entry("properties").or_insert_with(|| json!({}));
            Value::Object(map)
        }
        _ => json!({"type": "object", "properties": {}}),
    }
}

fn collapse_tuple_items(arr: Vec<Value>) -> Value {
    let cleaned: Vec<Value> = arr
        .into_iter()
        .map(sanitize_schema_node)
        .filter(|v| v.is_object())
        .collect();
    if cleaned.is_empty() {
        return json!({"type": "string"});
    }
    let first = &cleaned[0];
    if cleaned.iter().all(|item| item == first) {
        return first.clone();
    }
    let mut unique = Vec::new();
    for item in cleaned {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    json!({ "anyOf": unique })
}

fn sanitize_schema_node(value: Value) -> Value {
    let Value::Object(mut map) = value else {
        return json!({});
    };

    // Convert Draft 2020-12 `prefixItems: [...]` (+ optional `items: false`) into
    // a single object `items` schema so Moonshot/OpenAI never see tuple arrays or booleans.
    if let Some(prefix) = map.remove("prefixItems") {
        if let Value::Array(arr) = prefix {
            let len = arr.len();
            if len > 0 && matches!(map.get("items"), Some(Value::Bool(false))) {
                map.entry("minItems").or_insert_with(|| json!(len));
                map.entry("maxItems").or_insert_with(|| json!(len));
            }
            let collapsed = collapse_tuple_items(arr);
            if !matches!(map.get("items"), Some(Value::Object(_))) {
                map.insert("items".into(), collapsed);
            }
        }
    }

    if let Some(items) = map.remove("items") {
        let fixed_items = match items {
            Value::Object(_) => sanitize_schema_node(items),
            Value::Array(arr) => {
                let len = arr.len();
                if len > 0 {
                    map.entry("minItems").or_insert_with(|| json!(len));
                    map.entry("maxItems").or_insert_with(|| json!(len));
                }
                collapse_tuple_items(arr)
            }
            _ => json!({"type": "string"}),
        };
        map.insert("items".into(), fixed_items);
    } else if map.get("type").and_then(Value::as_str) == Some("array") {
        map.insert("items".into(), json!({"type": "string"}));
    }

    for dict_key in ["properties", "patternProperties", "$defs", "definitions"] {
        if let Some(Value::Object(props)) = map.remove(dict_key) {
            let cleaned = props
                .into_iter()
                .map(|(k, v)| (k, sanitize_schema_node(v)))
                .collect();
            map.insert(dict_key.into(), Value::Object(cleaned));
        }
    }

    for list_key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(variants)) = map.remove(list_key) {
            let cleaned: Vec<Value> = variants.into_iter().map(sanitize_schema_node).collect();
            map.insert(list_key.into(), Value::Array(cleaned));
        }
    }

    if let Some(not_schema) = map.remove("not") {
        map.insert("not".into(), sanitize_schema_node(not_schema));
    }

    if let Some(Value::Object(ap)) = map.get("additionalProperties").cloned() {
        map.insert(
            "additionalProperties".into(),
            sanitize_schema_node(Value::Object(ap)),
        );
    }

    Value::Object(map)
}

#[derive(Debug, Default, Clone)]
pub struct ChatOptions {
    pub model: Option<Model>,
    /// Override model ID string (for multi-provider routing). When set,
    /// takes precedence over `model`.
    pub model_name: Option<String>,
    pub effort: Option<ReasoningEffort>,
    pub max_tokens: Option<u32>,
    pub tools: Vec<ToolDef>,
    /// Base URL for the chat completions endpoint (only for OpenAI-compatible
    /// providers). Default uses DeepSeek endpoint if None.
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThinkingSwitch {
    #[serde(rename = "type")]
    pub kind: String, // "enabled" | "disabled"
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

/// Events emitted while a streamed completion is in flight.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Reasoning(String),
    Content(String),
    ToolCallStart { index: usize, id: String, name: String },
    ToolCallArgs { index: usize, delta: String },
    ToolCallSignature { index: usize, signature: String },
    Done { finish_reason: Option<String>, usage: Option<Usage> },
}

/// Parse one SSE `data:` payload into stream events. Empty result = not a data
/// chunk we care about (e.g. `[DONE]`, comments, keepalives).
pub fn parse_stream_chunk(payload: &str) -> Result<Vec<StreamEvent>> {
    let payload = payload.trim();
    if payload.is_empty() || payload == "[DONE]" {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_str(payload)?;
    if let Some((status, message)) = crate::provider::extract_sse_error(&v) {
        return Err(Error::Api { status, message });
    }
    let mut events = Vec::new();
    let Some(choices) = v.get("choices").and_then(Value::as_array) else {
        return Ok(events);
    };
    for choice in choices {
        let Some(delta) = choice.get("delta") else { continue };
        if let Some(r) = delta.get("reasoning_content").and_then(Value::as_str) {
            if !r.is_empty() {
                events.push(StreamEvent::Reasoning(r.to_string()));
            }
        }
        if let Some(c) = delta.get("content").and_then(Value::as_str) {
            if !c.is_empty() {
                events.push(StreamEvent::Content(c.to_string()));
            }
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tcs {
                let index = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    let name = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    events.push(StreamEvent::ToolCallStart {
                        index,
                        id: id.to_string(),
                        name: name.to_string(),
                    });
                }
                if let Some(args) = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                {
                    if !args.is_empty() {
                        events.push(StreamEvent::ToolCallArgs {
                            index,
                            delta: args.to_string(),
                        });
                    }
                }
            }
        }
        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
            let usage = v.get("usage").and_then(|u| {
                if u.is_null() {
                    None
                } else {
                    serde_json::from_value::<Usage>(u.clone()).ok()
                }
            });
            events.push(StreamEvent::Done {
                finish_reason: Some(fr.to_string()),
                usage,
            });
        }
    }
    Ok(events)
}

/// One message in the OpenAI-compatible wire shape.
///
/// Messages without images keep `content` as a plain string (the format every
/// compatible server understands). With images, `content` becomes the
/// multimodal part array. `images` itself is never sent as a field.
fn wire_message(m: &Message) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("role".into(), json!(m.role));
    if m.images.is_empty() {
        out.insert("content".into(), json!(m.content));
    } else {
        let mut parts = Vec::with_capacity(m.images.len() + 1);
        if !m.content.is_empty() {
            parts.push(json!({"type": "text", "text": m.content}));
        }
        for img in &m.images {
            parts.push(json!({
                "type": "image_url",
                "image_url": { "url": img.data_uri() }
            }));
        }
        out.insert("content".into(), Value::Array(parts));
    }
    if !m.tool_calls.is_empty() {
        let calls: Vec<Value> = m
            .tool_calls
            .iter()
            .map(|tc| {
                // Ensure arguments is valid JSON on the wire. Providers like Groq
                // strictly validate function.arguments (failing with 400 "invalid JSON
                // in messages[...].tool_calls[...].function.arguments: unexpected end
                // of JSON input" if a previous stream was interrupted or cut off).
                let raw_args = tc.function.arguments.trim();
                let safe_args = if raw_args.is_empty() {
                    "{}".to_string()
                } else if serde_json::from_str::<Value>(raw_args).is_ok() {
                    tc.function.arguments.clone()
                } else {
                    // Argument was cut off or malformed: serialize empty object or raw string inside JSON
                    json!({"_truncated_args": raw_args}).to_string()
                };
                json!({
                    "id": tc.id,
                    "type": tc.kind,
                    "function": {
                        "name": tc.function.name,
                        "arguments": safe_args,
                    }
                })
            })
            .collect();
        out.insert("tool_calls".into(), Value::Array(calls));
    }
    if let Some(id) = &m.tool_call_id {
        out.insert("tool_call_id".into(), json!(id));
    }
    Value::Object(out)
}

fn build_body(messages: &[Message], opts: &ChatOptions) -> Value {
    // Use explicit model_name string if provided (multi-provider routing),
    // else fall back to the Model enum (legacy DeepSeek).
    // model string: explicit name overrides the enum.
    let model_str = opts
        .model_name
        .clone()
        .unwrap_or_else(|| match opts.model.unwrap_or(Model::Flash) {
            Model::Flash => "deepseek-flash".to_string(),
            Model::V4Pro => "deepseek-v4-pro".to_string(),
        });
    // A routing prefix (`openrouter/`, `fpt/`, `deepseek/`, …) belongs to the
    // factory, not the wire. Providers expect the bare model id.
    let model = crate::provider::strip_routing_prefix(&model_str).to_string();
    let family = crate::provider::provider_family(&model_str);
    let is_deepseek = family == "deepseek"
        || model.starts_with("deepseek-v4")
        || model.starts_with("deepseek-flash");
    let effort = opts.effort.unwrap_or(ReasoningEffort::None);
    let thinking = if matches!(family, "openai" | "lmstudio" | "aura-local" | "ollama") {
        serde_json::Value::Null
    } else {
        let kind = match effort {
            ReasoningEffort::None => "disabled",
            _ => "enabled",
        };
        serde_json::json!({ "type": kind })
    };
    let is_gemini = model.to_ascii_lowercase().contains("gemini");
    let tools = if opts.tools.is_empty() {
        None
    } else {
        Some(
            opts.tools
                .iter()
                .map(|t| {
                    let params = if is_gemini {
                        crate::provider::google::sanitize_google_parameters(&t.parameters)
                    } else {
                        t.parameters.clone()
                    };
                    serde_json::json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": params,
                        }
                    })
                })
                .collect::<Vec<_>>(),
        )
    };
    // `max` is DeepSeek-specific; OpenAI/LM Studio/local endpoints reject it (400).
    let effort_value = match effort {
        ReasoningEffort::None => serde_json::Value::Null,
        ReasoningEffort::Max if !is_deepseek => serde_json::Value::String("high".into()),
        e => serde_json::to_value(e).unwrap_or(serde_json::Value::Null),
    };
    let mut body = serde_json::json!({
        "model": model,
        "messages": messages.iter().map(wire_message).collect::<Vec<_>>(),
        "stream": true,
        "stream_options": { "include_usage": true },
        "reasoning_effort": effort_value,
        "max_tokens": opts.max_tokens,
        "tools": tools,
    });
    if !thinking.is_null() {
        body["thinking"] = thinking;
    }
    body
}

const HEALABLE_PARAMS: &[&str] = &[
    "thinking",
    "reasoning_effort",
    "stream_options",
    "presence_penalty",
    "frequency_penalty",
    "temperature",
    "top_p",
];

fn extract_rejected_param(
    body: &serde_json::Map<String, serde_json::Value>,
    msg: &str,
) -> Option<&'static str> {
    let lower = msg.to_ascii_lowercase();
    HEALABLE_PARAMS
        .iter()
        .copied()
        .find(|p| body.contains_key(*p) && lower.contains(p))
}

/// Hint for HTTP 401 failures when the stored credential is visibly malformed or
/// belongs to another provider. Never logs or embeds any part of the key itself.
pub fn auth_error_hint(model: Option<&str>, api_key: &str) -> Option<&'static str> {
    if api_key.is_empty() {
        return None;
    }
    let trimmed = api_key.trim();
    if trimmed != api_key || trimmed.chars().any(char::is_whitespace) {
        return Some(
            "stored key contains whitespace (looks like pasted prose rather than an API token) — replace it in Model Factory or ~/.aura/keys.json",
        );
    }
    let wrong: &[(&str, &str)] = &[
        ("sk-or-v1-", "an OpenRouter key"),
        ("sk-or-", "an OpenRouter key"),
        ("sk-ant-", "an Anthropic key"),
        ("gsk_", "a Groq key"),
        ("r8_", "a Replicate key"),
        ("AIza", "a Google API key"),
    ];
    let hit = wrong.iter().find(|(p, _)| trimmed.starts_with(p))?;
    let is_openrouter = model.is_some_and(|m| m.starts_with("openrouter/"));
    if hit.1.contains("OpenRouter") && is_openrouter {
        return None;
    }
    Some(match hit.1 {
        "an OpenRouter key" => "stored key is an OpenRouter key saved into another provider's slot",
        "an Anthropic key" => "stored key is an Anthropic key saved into another provider's slot",
        "a Groq key" => "stored key is a Groq key saved into another provider's slot",
        "a Replicate key" => "stored key is a Replicate key saved into another provider's slot",
        "a Google API key" => "stored key is a Google API key saved into another provider's slot",
        _ => "stored key belongs to a different provider",
    })
}

/// Kick off a streamed completion. Returns a receiver of events; errors are
/// delivered as `Err` over the channel. Dropping the receiver cancels the task.
pub fn stream_chat(
    http: reqwest::Client,
    api_key: &str,
    messages: Vec<Message>,
    opts: ChatOptions,
) -> tokio::sync::mpsc::Receiver<Result<StreamEvent>> {
    // Defer to vendor-specific transports where needed so the OpenAI-compat
    // path stays the default for the openapi-compatible 90%.
    if let Some(model) = opts.model_name.as_deref() {
        let base_url = opts.base_url.clone();
        match crate::provider::detect_provider_kind(model) {
            TransportClass::Anthropic => {
                return crate::provider::stream_anthropic(
                    http, api_key, base_url.as_deref(), messages, opts,
                );
            }
            TransportClass::Google => {
                return crate::provider::stream_google(
                    http, api_key, base_url.as_deref(), messages, opts,
                );
            }
            TransportClass::Codex => return crate::provider::codex::stream_chat(messages, opts),
            TransportClass::OpenAiCompatible => {}
        }
    }
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<StreamEvent>>(256);
    let api_key = api_key.to_string();
    tokio::spawn(async move {
        let mut body = build_body(&messages, &opts);
        let base = opts.base_url.clone().unwrap_or_else(|| API_BASE.to_string());
        let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
        let resp = {
            let mut attempt = 0usize;
            loop {
                // A server may accept the connection and then never send response
                // headers. The body-stream timeout below cannot see that, so the
                // request itself needs the same deadline or the turn hangs forever
                // with the UI stuck on "Working…".
                let mut req = http.post(&endpoint).json(&body);
                if !api_key.is_empty() && api_key != "local" && api_key != "custom" {
                    req = req.bearer_auth(&api_key);
                }
                if endpoint.contains("opencode.ai") {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    req = req
                        .header("User-Agent", "opencode/1.2.0")
                        .header("x-opencode-session", format!("ses_{ts:x}"))
                        .header("x-opencode-request", format!("req_{ts:x}_{attempt}"))
                        .header("x-opencode-client", "cli");
                }
                let r = match timeout(STREAM_IDLE_TIMEOUT, req.send()).await {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => {
                        let _ = tx.send(Err(Error::Http(e))).await;
                        return;
                    }
                    Err(_elapsed) => {
                        let _ = tx
                            .send(Err(Error::Api {
                                status: 0,
                                message: format!(
                                    "no response after {}s — server stalled, request dropped",
                                    STREAM_IDLE_TIMEOUT.as_secs()
                                ),
                            }))
                            .await;
                        return;
                    }
                };
                if r.status().is_success() {
                    break r;
                }
                let status = r.status().as_u16();
                let mut message = r.text().await.unwrap_or_default();
                if status == 400 && attempt < HEALABLE_PARAMS.len() {
                    if let Some(obj) = body.as_object_mut() {
                        if let Some(param) = extract_rejected_param(obj, &message) {
                            obj.remove(param);
                            attempt += 1;
                            continue;
                        }
                    }
                }
                if status == 401 {
                    if let Some(hint) = auth_error_hint(opts.model_name.as_deref(), &api_key) {
                        message = format!("{message} ({hint})");
                    }
                }
                let _ = tx.send(Err(Error::Api { status, message })).await;
                return;
            }
        };
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        loop {
            let chunk = match timeout(STREAM_IDLE_TIMEOUT, stream.next()).await {
                Ok(Some(c)) => c,
                Ok(None) => {
                    if !buf.trim().is_empty() {
                        for line in buf.lines() {
                            let Some(payload) = line.strip_prefix("data:") else { continue };
                            match parse_stream_chunk(payload) {
                                Ok(events) => {
                                    for ev in events {
                                        if tx.send(Ok(ev)).await.is_err() {
                                            return;
                                        }
                                    }
                                }
                                Err(e) => {
                                    let _ = tx.send(Err(e)).await;
                                    return;
                                }
                            }
                        }
                    }
                    break; // stream ended cleanly
                }
                Err(_elapsed) => {
                    let _ = tx
                        .send(Err(Error::Api {
                            status: 0,
                            message: format!(
                                "stream idle for {}s — server stalled, connection dropped",
                                STREAM_IDLE_TIMEOUT.as_secs()
                            ),
                        }))
                        .await;
                    return;
                }
            };
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    let _ = tx.send(Err(Error::Http(e))).await;
                    return;
                }
            };
            let normalized = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            buf.push_str(&normalized);
            // SSE frames are separated by blank lines.
            while let Some(pos) = buf.find("\n\n") {
                let frame: String = buf.drain(..pos + 2).collect();
                for line in frame.lines() {
                    let Some(payload) = line.strip_prefix("data:") else { continue };
                    match parse_stream_chunk(payload) {
                        Ok(events) => {
                            for ev in events {
                                if tx.send(Ok(ev)).await.is_err() {
                                    return; // receiver dropped: cancelled
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e)).await;
                            return;
                        }
                    }
                }
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_and_reasoning_deltas() {
        let payload = r#"{"id":"1","choices":[{"index":0,"delta":{"content":"Hi","reasoning_content":"think"},"finish_reason":null}]}"#;
        let events = parse_stream_chunk(payload).unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], StreamEvent::Reasoning(r) if r == "think"));
        assert!(matches!(&events[1], StreamEvent::Content(c) if c == "Hi"));
    }

    #[test]
    fn parses_tool_call_start_and_args() {
        let start = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"echo","arguments":""}}]},"finish_reason":null}]}"#;
        let args = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"text\":"}}]},"finish_reason":null}]}"#;
        let events = parse_stream_chunk(start).unwrap();
        assert!(matches!(&events[0], StreamEvent::ToolCallStart { name, .. } if name == "echo"));
        let events = parse_stream_chunk(args).unwrap();
        assert!(matches!(&events[0], StreamEvent::ToolCallArgs { delta, .. } if delta.contains("text")));
    }

    #[test]
    fn parses_done_with_usage() {
        let payload = r#"{"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":17,"completion_tokens":9,"total_tokens":26}}"#;
        let events = parse_stream_chunk(payload).unwrap();
        match &events[0] {
            StreamEvent::Done { finish_reason, usage } => {
                assert_eq!(finish_reason.as_deref(), Some("stop"));
                assert_eq!(usage.as_ref().unwrap().total_tokens, 26);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn ignores_done_sentinel_and_blank() {
        assert!(parse_stream_chunk("[DONE]").unwrap().is_empty());
        assert!(parse_stream_chunk("  ").unwrap().is_empty());
    }

    #[test]
    fn parse_stream_chunk_surfaces_sse_error_frames() {
        let payload = r#"{"error":{"message":"Engine protocol predict stream returned an error: decode() failed"}}"#;
        let err = parse_stream_chunk(payload).unwrap_err().to_string();
        assert!(err.contains("decode() failed"), "{err}");
    }

    #[test]
    fn body_disables_thinking_on_none_effort() {
        let opts = ChatOptions { effort: Some(ReasoningEffort::None), ..Default::default() };
        let body = build_body(&[], &opts);
        assert_eq!(body["thinking"]["type"], "disabled");
        assert!(body["reasoning_effort"].is_null());
    }

    #[test]
    fn body_sends_the_wire_model_without_the_factory_prefix() {
        let opts = ChatOptions {
            model_name: Some("openrouter/anthropic/claude-3.5-sonnet".into()),
            ..Default::default()
        };
        let body = build_body(&[], &opts);
        assert_eq!(body["model"], "anthropic/claude-3.5-sonnet");
    }

    #[test]
    fn body_enables_thinking_and_tools() {
        let opts = ChatOptions {
            effort: Some(ReasoningEffort::High),
            tools: vec![ToolDef {
                name: "echo".into(),
                description: "echo".into(),
                parameters: serde_json::json!({"type":"object","properties":{}}),
            }],
            ..Default::default()
        };
        let body = build_body(&[], &opts);
        assert_eq!(body["thinking"]["type"], "enabled");
        assert_eq!(body["reasoning_effort"], "high");
        assert_eq!(body["tools"][0]["function"]["name"], "echo");
    }

    #[test]
    fn body_clamps_max_effort_to_high_for_non_deepseek_providers() {
        let lm_opts = ChatOptions {
            model_name: Some("lmstudio/liquid/lfm2.5-1.2b".into()),
            effort: Some(ReasoningEffort::Max),
            ..Default::default()
        };
        let lm_body = build_body(&[], &lm_opts);
        assert_eq!(lm_body["reasoning_effort"], "high");
        assert!(lm_body.get("thinking").is_none());

        let ds_opts = ChatOptions {
            model_name: Some("deepseek-v4-pro".into()),
            effort: Some(ReasoningEffort::Max),
            ..Default::default()
        };
        let ds_body = build_body(&[], &ds_opts);
        assert_eq!(ds_body["reasoning_effort"], "max");
        assert_eq!(ds_body["thinking"]["type"], "enabled");
    }

    #[test]
    fn tool_result_message_serializes_with_call_id() {
        let m = Message::tool_result("call_1", "output");
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["role"], "tool");
        assert_eq!(v["tool_call_id"], "call_1");
    }

    #[test]
    fn to_api_strips_display_fields() {
        let mut m = Message::user("hi");
        m.reasoning_content = "secret thought".into();
        let wire = m.to_api();
        assert!(wire.reasoning_content.is_empty());
        assert!(wire.ts.is_none());
        assert_eq!(wire.content, "hi");
    }

    #[test]
    fn text_message_stays_a_plain_string_on_the_wire() {
        let m = Message::user("hello");
        let body = build_body(&[m], &ChatOptions::default());
        assert_eq!(body["messages"][0]["content"], "hello");
        assert!(body["messages"][0].get("images").is_none());
    }

    #[test]
    fn image_message_becomes_content_parts() {
        let mut m = Message::user("what is this?");
        m.images = vec![ImagePart {
            mime: "image/png".into(),
            data: "aGVsbG8=".into(),
        }];
        let body = build_body(&[m], &ChatOptions::default());
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "what is this?");
        assert_eq!(content[1]["type"], "image_url");
        assert_eq!(
            content[1]["image_url"]["url"],
            "data:image/png;base64,aGVsbG8="
        );
        assert!(
            body["messages"][0].get("images").is_none(),
            "images are expanded into content, never sent as a field"
        );
    }

    #[test]
    fn image_only_message_has_no_empty_text_part() {
        let mut m = Message::user("");
        m.images = vec![ImagePart {
            mime: "image/jpeg".into(),
            data: "eA==".into(),
        }];
        let body = build_body(&[m], &ChatOptions::default());
        let content = body["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "image_url");
    }

    /// The API rejected a request with `missing field type` — every assistant
    /// tool call must carry `"type": "function"`, and nothing else.
    #[test]
    fn assistant_tool_calls_serialize_for_the_wire() {
        let mut m = Message::user("");
        m.role = "assistant".into();
        m.tool_calls = vec![ToolCall::new("call_1", 0, "cmd_echo", "{\"text\":\"hi\"}")];

        let v = serde_json::to_value(&m).unwrap();
        let call = &v["tool_calls"][0];

        assert_eq!(call["id"], "call_1");
        assert_eq!(call["type"], "function");
        assert_eq!(call["function"]["name"], "cmd_echo");
        assert_eq!(call["function"]["arguments"], "{\"text\":\"hi\"}");
        assert!(
            call.get("index").is_none(),
            "index is local bookkeeping and must not reach the API"
        );
    }

    #[test]
    fn assistant_tool_calls_sanitize_malformed_json_for_the_wire() {
        let mut m = Message::user("");
        m.role = "assistant".into();
        m.tool_calls = vec![ToolCall::new("call_cutoff", 0, "write_file", "{\"content\": \"")];

        let body = build_body(&[m], &ChatOptions::default());
        let call = &body["messages"][0]["tool_calls"][0];

        assert_eq!(call["id"], "call_cutoff");
        let args_str = call["function"]["arguments"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(args_str).expect("arguments must be valid JSON");
        assert_eq!(parsed["_truncated_args"], "{\"content\": \"");
    }

    #[test]
    fn empty_parameters_become_an_object_schema() {
        let out = normalize_parameters(json!({}));
        assert_eq!(out["type"], "object");
        assert_eq!(out["properties"], json!({}));
    }

    #[test]
    fn partial_schemas_get_type_injected() {
        let out = normalize_parameters(json!({
            "properties": {"text": {"type": "string"}},
            "required": ["text"]
        }));
        assert_eq!(out["type"], "object");
        assert_eq!(out["properties"]["text"]["type"], "string");
        assert_eq!(out["required"][0], "text");
    }

    #[test]
    fn complete_schemas_pass_through_and_non_objects_fall_back() {
        let full = json!({"type": "object", "properties": {"a": {"type": "number"}}});
        assert_eq!(normalize_parameters(full.clone()), full);
        let out = normalize_parameters(json!("not-a-schema"));
        assert_eq!(out["type"], "object");
    }

    #[test]
    fn tuple_and_boolean_items_become_moonshot_compatible_object_schemas() {
        // Reproduces the exact `properties.fallback.properties.probabilityBetween.items`
        // Moonshot 400 caused by MCP tuple schemas (`items: [{type:number}, {type:number}]`
        // or Draft 2020-12 `prefixItems` + `items: false`).
        let draft07_tuple = json!({
            "type": "object",
            "properties": {
                "fallback": {
                    "type": "object",
                    "properties": {
                        "probabilityBetween": {
                            "type": "array",
                            "items": [
                                { "type": "number" },
                                { "type": "number" }
                            ]
                        }
                    }
                }
            }
        });
        let out = normalize_parameters(draft07_tuple);
        let pb = &out["properties"]["fallback"]["properties"]["probabilityBetween"];
        assert!(pb["items"].is_object(), "items must be a JSON object: {pb}");
        assert_eq!(pb["items"], json!({ "type": "number" }));
        assert_eq!(pb["minItems"], 2);
        assert_eq!(pb["maxItems"], 2);

        let draft2020 = json!({
            "type": "object",
            "properties": {
                "pair": {
                    "type": "array",
                    "prefixItems": [{ "type": "string" }, { "type": "number" }],
                    "items": false
                }
            }
        });
        let out2 = normalize_parameters(draft2020);
        let pair = &out2["properties"]["pair"];
        assert!(pair.get("prefixItems").is_none());
        assert!(pair["items"].is_object(), "items must be an object: {pair}");
        assert!(pair["items"]["anyOf"].is_array());
        assert_eq!(pair["minItems"], 2);
        assert_eq!(pair["maxItems"], 2);
    }

    #[test]
    fn tool_call_round_trips_without_index() {
        let call = ToolCall::new("call_9", 3, "ping", "{}");
        let json = serde_json::to_string(&call).unwrap();
        assert!(!json.contains("index"));
        let back: ToolCall = serde_json::from_str(&json).unwrap();
        assert_eq!(back.index, 0); // defaulted, never needed after streaming
        assert_eq!(back.kind, "function");
        assert_eq!(back.function.name, "ping");
    }

    #[test]
    fn param_healing_and_auth_hints_catch_common_failures() {
        let body = serde_json::json!({
            "model": "test",
            "thinking": {"type": "enabled"},
            "presence_penalty": 0.3
        });
        let obj = body.as_object().unwrap();
        assert_eq!(
            extract_rejected_param(obj, "Validation: `presence_penalty` is fixed at 0"),
            Some("presence_penalty")
        );
        assert_eq!(
            extract_rejected_param(obj, "unknown parameter `thinking`"),
            Some("thinking")
        );
        assert_eq!(extract_rejected_param(obj, "unrelated 400 error"), None);

        assert!(auth_error_hint(Some("openrouter/foo"), "and th pasted prose")
            .unwrap()
            .contains("whitespace"));
        assert!(auth_error_hint(Some("kimi/kimi-k3"), "sk-or-v1-abc123")
            .unwrap()
            .contains("OpenRouter"));
        assert_eq!(auth_error_hint(Some("openrouter/foo"), "sk-or-v1-abc123"), None);
    }
}
