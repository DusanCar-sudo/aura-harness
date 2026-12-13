//! Google Gemini generateContent stream provider.
//! Endpoint: POST https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?key={api_key}&alt=sse
//! Body: { contents, systemInstruction?, tools?, generationConfig }.

use crate::api::{ChatOptions, Message, ReasoningEffort, StreamEvent, ToolDef, Usage};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::mpsc;

/// Monotonic counter so synthesized Gemini tool-call IDs never collide across
/// rounds in multi-step agent loops or UI tool cards.
static NEXT_GOOGLE_CALL_ID: AtomicU64 = AtomicU64::new(1);

pub fn stream_chat(
    http: reqwest::Client,
    api_key: &str,
    base_url: Option<&str>,
    messages: Vec<Message>,
    opts: ChatOptions,
) -> mpsc::Receiver<Result<StreamEvent>> {
    let (tx, rx) = mpsc::channel::<Result<StreamEvent>>(256);
    let raw_model = opts
        .model_name
        .clone()
        .unwrap_or_else(|| "gemini-2.5-flash".to_string());
    let model_name = crate::provider::strip_routing_prefix(&raw_model).to_string();
    let base = base_url
        .unwrap_or("https://generativelanguage.googleapis.com")
        .trim_end_matches('/')
        .trim_end_matches("/v1beta")
        .to_string();
    let api_key = api_key.to_string();
    let body = build_google_body(&messages, &opts);

    tokio::spawn(async move {
        let url = format!(
            "{base}/v1beta/models/{model_name}:streamGenerateContent?key={api_key}&alt=sse"
        );
        let resp = tokio::time::timeout(
            crate::api::STREAM_IDLE_TIMEOUT,
            http.post(&url).json(&body).send(),
        )
        .await;
        let resp = match resp {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                let _ = tx.send(Err(Error::Http(e))).await;
                return;
            }
            Err(_) => {
                let _ = tx
                    .send(Err(Error::Api {
                        status: 0,
                        message: format!(
                            "no response after {}s — server stalled, request dropped",
                            crate::api::STREAM_IDLE_TIMEOUT.as_secs()
                        ),
                    }))
                    .await;
                return;
            }
        };
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let message = resp.text().await.unwrap_or_default();
            let _ = tx.send(Err(Error::Api { status, message })).await;
            return;
        }
        let mut stream = resp.bytes_stream();
        use futures::StreamExt;
        let mut buf = String::new();
        let mut state = StreamState::default();
        loop {
            let next =
                tokio::time::timeout(crate::api::STREAM_IDLE_TIMEOUT, stream.next()).await;
            match next {
                Ok(Some(Ok(b))) => {
                    let chunk = String::from_utf8_lossy(&b).replace("\r\n", "\n");
                    buf.push_str(&chunk);
                    while let Some(pos) = buf.find("\n\n") {
                        let frame: String = buf.drain(..pos + 2).collect();
                        if let Some(err) = crate::provider::extract_frame_error(&frame) {
                            let _ = tx.send(Err(err)).await;
                            return;
                        }
                        for ev in state.parse_frame(&frame) {
                            if tx.send(Ok(ev)).await.is_err() {
                                return;
                            }
                        }
                    }
                }
                Ok(Some(Err(e))) => {
                    let _ = tx.send(Err(Error::Http(e))).await;
                    return;
                }
                Ok(None) => {
                    if !buf.trim().is_empty() {
                        if let Some(err) = crate::provider::extract_frame_error(&buf) {
                            let _ = tx.send(Err(err)).await;
                            return;
                        }
                        for ev in state.parse_frame(&buf) {
                            if tx.send(Ok(ev)).await.is_err() {
                                return;
                            }
                        }
                    }
                    break;
                }
                Err(_) => {
                    let _ = tx
                        .send(Err(Error::Api {
                            status: 0,
                            message: "stream idle for 90s — server stalled".into(),
                        }))
                        .await;
                    return;
                }
            }
        }
        let finish = if state.saw_tool_call {
            "tool_calls"
        } else {
            state.finish_reason.as_deref().unwrap_or("stop")
        };
        let _ = tx
            .send(Ok(StreamEvent::Done {
                finish_reason: Some(finish.to_string()),
                usage: state.usage,
            }))
            .await;
    });
    rx
}

/// Build the complete Gemini `v1beta` generateContent JSON payload.
pub fn build_google_body(messages: &[Message], opts: &ChatOptions) -> Value {
    let max_tokens = opts.max_tokens.unwrap_or(8192);
    let mut call_names: BTreeMap<String, String> = BTreeMap::new();
    let mut turns: Vec<(&'static str, Vec<Value>)> = Vec::new();
    let mut system_text = String::new();

    let push_turn = |turns: &mut Vec<(&'static str, Vec<Value>)>,
                     role: &'static str,
                     mut new_parts: Vec<Value>| {
        if new_parts.is_empty() {
            return;
        }
        if let Some((last_role, last_parts)) = turns.last_mut() {
            if *last_role == role {
                last_parts.append(&mut new_parts);
                return;
            }
        }
        turns.push((role, new_parts));
    };

    for m in messages {
        match m.role.as_str() {
            "system" => {
                if !m.content.is_empty() {
                    if !system_text.is_empty() {
                        system_text.push_str("\n\n");
                    }
                    system_text.push_str(&m.content);
                }
            }
            "assistant" => {
                let mut parts = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({"text": m.content}));
                }
                for tc in &m.tool_calls {
                    if !tc.id.is_empty() && !tc.function.name.is_empty() {
                        call_names.insert(tc.id.clone(), tc.function.name.clone());
                    }
                    let args = crate::provider::parse_args_object(&tc.function.arguments);
                    let sig = tc
                        .thought_signature
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("skip_thought_signature_validator");
                    parts.push(json!({
                        "functionCall": {
                            "name": tc.function.name,
                            "args": args,
                        },
                        "thoughtSignature": sig,
                    }));
                }
                push_turn(&mut turns, "model", parts);
            }
            "tool" => {
                let fn_name = m
                    .tool_call_id
                    .as_deref()
                    .and_then(|id| call_names.get(id))
                    .map(String::as_str)
                    .unwrap_or("tool");
                let part = json!({
                    "functionResponse": {
                        "name": fn_name,
                        "response": { "result": m.content },
                    }
                });
                push_turn(&mut turns, "user", vec![part]);
            }
            _ => {
                let mut parts = Vec::with_capacity(m.images.len() + 1);
                if !m.content.is_empty() {
                    parts.push(json!({"text": m.content}));
                }
                for img in &m.images {
                    parts.push(json!({
                        "inlineData": { "mimeType": img.mime, "data": img.data }
                    }));
                }
                push_turn(&mut turns, "user", parts);
            }
        }
    }

    let contents: Vec<Value> = turns
        .into_iter()
        .map(|(role, parts)| json!({ "role": role, "parts": parts }))
        .collect();

    let mut gen_cfg = json!({ "maxOutputTokens": max_tokens });
    if let Some(effort) = opts.effort {
        let model_low = opts
            .model_name
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        if model_low.contains("2.5") {
            let is_pro = model_low.contains("pro");
            let budget: u32 = match effort {
                ReasoningEffort::None => if is_pro { 128 } else { 0 },
                ReasoningEffort::Low => 1024,
                ReasoningEffort::High => 8192,
                ReasoningEffort::Max => 24576,
            };
            gen_cfg["thinkingConfig"] = json!({
                "thinkingBudget": budget,
                "includeThoughts": budget > 0,
            });
        }
    }

    let mut body = json!({
        "contents": contents,
        "generationConfig": gen_cfg,
    });
    if !system_text.is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": system_text}]});
    }
    if !opts.tools.is_empty() {
        let decls: Vec<Value> = opts.tools.iter().map(to_google_tool).collect();
        body["tools"] = json!([{ "functionDeclarations": decls }]);
    }
    body
}

fn to_google_tool(t: &ToolDef) -> Value {
    json!({
        "name": t.name,
        "description": t.description,
        "parameters": sanitize_google_parameters(&t.parameters),
    })
}

/// Sanitize top-level tool `parameters` for Gemini / Vertex `Schema` proto.
pub(crate) fn sanitize_google_parameters(v: &Value) -> Value {
    let mut params = sanitize_google_schema(v);
    if let Some(obj) = params.as_object_mut() {
        obj.insert("type".into(), Value::String("object".into()));
    } else {
        params = json!({ "type": "object" });
    }
    params
}

/// Clean JSON Schema down to the strict subset Gemini `v1beta` `Schema` accepts:
/// - `type` must be a single scalar string (flattens nullable arrays like
///   `["string", "null"]` into `"string"` + `"nullable": true` and unwraps
///   `anyOf`/`oneOf`/`allOf`).
/// - `enum` must only contain `string` values AND only on `type: "string"`
///   (numeric/boolean enums are documented in `description` and stripped from
///   `enum` so Gemini neither throws `TYPE_STRING` nor `only allowed for STRING`).
/// - Drops unsupported keywords (`$schema`, `additionalProperties`, `default`,
///   numeric bounds, empty `properties: {}`, non-Gemini string formats, and
///   `required` keys missing from `properties`).
fn sanitize_google_schema(v: &Value) -> Value {
    let Some(raw) = v.as_object() else {
        return json!({ "type": "object" });
    };

    // Unwrap `allOf` by merging subschema keys cleanly when no direct type/properties exist.
    let mut merged;
    let obj = if let Some(Value::Array(all_of)) = raw.get("allOf") {
        merged = raw.clone();
        merged.remove("allOf");
        merge_all_of(&mut merged, all_of);
        &merged
    } else {
        raw
    };

    let mut nullable = obj.get("nullable").and_then(Value::as_bool).unwrap_or(false);
    let mut desc_notes: Vec<String> = Vec::new();
    let mut base_desc = obj
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    // Resolve `type`: scalar string OR array like `["string", "null"]`.
    let (mut resolved_type, type_was_array) = match obj.get("type") {
        Some(Value::String(s)) => normalize_scalar_type(s, &mut nullable),
        Some(Value::Array(arr)) => {
            (pick_type_from_array(arr, &mut nullable, &mut desc_notes), true)
        }
        _ => (None, false),
    };

    // If `anyOf` / `oneOf` provides the actual schema (e.g. Pydantic `str | None`),
    // unwrap the first non-null variant cleanly rather than defaulting to `object`.
    let has_props = obj
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|p| !p.is_empty());
    if resolved_type.is_none() && !has_props {
        for comb_key in ["anyOf", "oneOf"] {
            if let Some(Value::Array(variants)) = obj.get(comb_key) {
                if let Some(unwrapped) =
                    unwrap_union_variant(variants, &mut nullable, base_desc.as_deref())
                {
                    return unwrapped;
                }
            }
        }
    }

    // Handle `const` when no explicit `type` or `enum` is present.
    let mut synth_string_enum: Option<Vec<Value>> = None;
    if let Some(const_val) = obj.get("const") {
        match const_val {
            Value::String(s) => {
                if resolved_type.is_none() {
                    resolved_type = Some("string");
                }
                if resolved_type == Some("string") {
                    synth_string_enum = Some(vec![Value::String(s.clone())]);
                } else {
                    desc_notes.push(format!("fixed value: {s}"));
                }
            }
            Value::Number(n) => {
                if resolved_type.is_none() {
                    resolved_type = Some(if n.is_i64() || n.is_u64() {
                        "integer"
                    } else {
                        "number"
                    });
                }
                desc_notes.push(format!("fixed value: {n}"));
            }
            Value::Bool(b) => {
                if resolved_type.is_none() {
                    resolved_type = Some("boolean");
                }
                desc_notes.push(format!("fixed value: {b}"));
            }
            _ => {}
        }
    }

    // Infer implicit `type` when missing in malformed/partial schemas.
    if resolved_type.is_none() {
        if has_props {
            resolved_type = Some("object");
        } else if obj.contains_key("items") {
            resolved_type = Some("array");
        } else if let Some(Value::Array(vals)) = obj.get("enum") {
            resolved_type = Some(infer_enum_type(vals, &mut nullable));
        } else if type_was_array || nullable {
            resolved_type = Some("string");
        }
    }
    let final_type = resolved_type.unwrap_or("object");

    let mut out = serde_json::Map::new();
    out.insert("type".into(), Value::String(final_type.into()));
    if nullable {
        out.insert("nullable".into(), Value::Bool(true));
    }

    // Properties (only emitted when non-empty).
    let mut prop_keys: Vec<String> = Vec::new();
    if let Some(Value::Object(props)) = obj.get("properties") {
        if !props.is_empty() {
            let mut cleaned = serde_json::Map::new();
            for (pk, pv) in props {
                prop_keys.push(pk.clone());
                cleaned.insert(pk.clone(), sanitize_google_schema(pv));
            }
            out.insert("properties".into(), Value::Object(cleaned));
        }
    }

    // `required`: keep only keys that actually exist inside emitted `properties`.
    if !prop_keys.is_empty() {
        if let Some(Value::Array(req)) = obj.get("required") {
            let filtered: Vec<Value> = req
                .iter()
                .filter_map(Value::as_str)
                .filter(|k| prop_keys.iter().any(|p| p == k))
                .map(|k| Value::String(k.to_string()))
                .collect();
            if !filtered.is_empty() {
                out.insert("required".into(), Value::Array(filtered));
            }
        }
    }

    // `items` (required by Gemini when `type == "array"`).
    if let Some(items_val) = obj.get("items") {
        let fixed_items = sanitize_google_items(items_val);
        out.insert("items".into(), fixed_items);
    } else if final_type == "array" {
        out.insert("items".into(), json!({ "type": "string" }));
    }

    if final_type == "array" {
        if let Some(min_i) = obj.get("minItems").and_then(Value::as_u64) {
            out.insert("minItems".into(), json!(min_i));
        }
        if let Some(max_i) = obj.get("maxItems").and_then(Value::as_u64) {
            out.insert("maxItems".into(), json!(max_i));
        }
    }

    // `enum`: Gemini only permits string items AND only when `type == "string"`.
    if let Some(Value::Array(raw_enum)) = obj.get("enum") {
        let mut string_vals = Vec::new();
        let mut raw_labels = Vec::new();
        for item in raw_enum {
            if item.is_null() {
                out.insert("nullable".into(), Value::Bool(true));
                continue;
            }
            let s = match item {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            if !raw_labels.contains(&s) {
                raw_labels.push(s.clone());
                string_vals.push(Value::String(s));
            }
        }
        if !string_vals.is_empty() {
            if final_type == "string" {
                out.insert("enum".into(), Value::Array(string_vals));
            } else {
                desc_notes.push(format!("allowed values: {}", raw_labels.join(", ")));
            }
        }
    } else if let Some(vals) = synth_string_enum {
        out.insert("enum".into(), Value::Array(vals));
    }

    // `format`: Gemini `STRING` only accepts `"enum"` or `"date-time"`.
    if let Some(Value::String(fmt)) = obj.get("format") {
        let f = fmt.trim();
        let supported = match final_type {
            "string" => matches!(f, "enum" | "date-time"),
            "integer" => matches!(f, "int32" | "int64"),
            "number" => matches!(f, "float" | "double"),
            _ => false,
        };
        if supported {
            out.insert("format".into(), Value::String(f.to_string()));
        } else if !f.is_empty() {
            desc_notes.push(format!("format: {f}"));
        }
    }

    if !desc_notes.is_empty() {
        let extra = desc_notes.join("; ");
        base_desc = Some(match base_desc {
            Some(existing) if !existing.contains(&extra) => format!("{existing} ({extra})"),
            Some(existing) => existing,
            None => extra,
        });
    }
    if let Some(desc) = base_desc {
        out.insert("description".into(), Value::String(desc));
    }

    Value::Object(out)
}

fn normalize_scalar_type(s: &str, nullable: &mut bool) -> (Option<&'static str>, bool) {
    match s.trim().to_ascii_lowercase().as_str() {
        "string" => (Some("string"), false),
        "number" => (Some("number"), false),
        "integer" => (Some("integer"), false),
        "boolean" => (Some("boolean"), false),
        "array" => (Some("array"), false),
        "object" => (Some("object"), false),
        "null" => {
            *nullable = true;
            (None, false)
        }
        _ => (Some("string"), false),
    }
}

fn pick_type_from_array(
    arr: &[Value],
    nullable: &mut bool,
    notes: &mut Vec<String>,
) -> Option<&'static str> {
    let mut non_null: Vec<&'static str> = Vec::new();
    for v in arr {
        if let Some(s) = v.as_str() {
            if s.eq_ignore_ascii_case("null") {
                *nullable = true;
                continue;
            }
            let (norm, _) = normalize_scalar_type(s, nullable);
            if let Some(ty) = norm {
                if !non_null.contains(&ty) {
                    non_null.push(ty);
                }
            }
        }
    }
    if non_null.len() > 1 {
        notes.push(format!("accepts: {}", non_null.join(" | ")));
        // Prefer string if both string and numeric appear, else first listed type.
        if non_null.contains(&"string") {
            return Some("string");
        }
    }
    non_null.into_iter().next()
}

fn infer_enum_type(vals: &[Value], nullable: &mut bool) -> &'static str {
    let mut saw_str = false;
    let mut saw_int = false;
    let mut saw_float = false;
    let mut saw_bool = false;
    for v in vals {
        match v {
            Value::Null => *nullable = true,
            Value::String(_) => saw_str = true,
            Value::Number(n) => {
                if n.is_i64() || n.is_u64() {
                    saw_int = true;
                } else {
                    saw_float = true;
                }
            }
            Value::Bool(_) => saw_bool = true,
            _ => saw_str = true,
        }
    }
    if saw_str {
        "string"
    } else if saw_float {
        "number"
    } else if saw_int {
        "integer"
    } else if saw_bool {
        "boolean"
    } else {
        "string"
    }
}

fn sanitize_google_items(items_val: &Value) -> Value {
    match items_val {
        Value::Object(_) => sanitize_google_schema(items_val),
        Value::Array(arr) => arr
            .iter()
            .find(|v| v.is_object())
            .map(sanitize_google_schema)
            .unwrap_or_else(|| json!({ "type": "string" })),
        _ => json!({ "type": "string" }),
    }
}

fn is_null_schema(v: &Value) -> bool {
    v.as_object()
        .and_then(|o| o.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("null"))
}

fn unwrap_union_variant(
    variants: &[Value],
    nullable: &mut bool,
    parent_desc: Option<&str>,
) -> Option<Value> {
    let mut non_null = Vec::new();
    for v in variants {
        if is_null_schema(v) {
            *nullable = true;
        } else if v.is_object() {
            non_null.push(v);
        }
    }
    let primary = non_null.first().copied()?;
    let mut sanitized = sanitize_google_schema(primary);
    if let Some(obj) = sanitized.as_object_mut() {
        if *nullable {
            obj.insert("nullable".into(), Value::Bool(true));
        }
        if let Some(pd) = parent_desc {
            if !obj.contains_key("description") {
                obj.insert("description".into(), Value::String(pd.to_string()));
            }
        }
    }
    Some(sanitized)
}

fn merge_all_of(target: &mut serde_json::Map<String, Value>, all_of: &[Value]) {
    let mut merged_props = target
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut merged_req: Vec<Value> = target
        .get("required")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for sub in all_of {
        let Some(sub_obj) = sub.as_object() else {
            continue;
        };
        if let Some(Value::Object(props)) = sub_obj.get("properties") {
            for (k, v) in props {
                merged_props.insert(k.clone(), v.clone());
            }
        }
        if let Some(Value::Array(req)) = sub_obj.get("required") {
            for r in req {
                if !merged_req.contains(r) {
                    merged_req.push(r.clone());
                }
            }
        }
        for key in ["type", "description", "items", "enum", "format", "nullable"] {
            if !target.contains_key(key) {
                if let Some(v) = sub_obj.get(key) {
                    target.insert(key.into(), v.clone());
                }
            }
        }
    }
    if !merged_props.is_empty() {
        target.insert("properties".into(), Value::Object(merged_props));
    }
    if !merged_req.is_empty() {
        target.insert("required".into(), Value::Array(merged_req));
    }
}

#[derive(Default)]
struct StreamState {
    next_call_idx: usize,
    saw_tool_call: bool,
    finish_reason: Option<String>,
    usage: Option<Usage>,
}

impl StreamState {
    fn parse_frame(&mut self, frame: &str) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        for line in frame.lines() {
            let Some(payload) = line.strip_prefix("data:") else {
                continue;
            };
            let payload = payload.trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(payload) else {
                continue;
            };
            if let Some(meta) = v.get("usageMetadata") {
                let prompt = meta
                    .get("promptTokenCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cand = meta
                    .get("candidatesTokenCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let total = meta
                    .get("totalTokenCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(prompt + cand);
                self.usage = Some(Usage {
                    prompt_tokens: prompt,
                    completion_tokens: cand,
                    total_tokens: total,
                });
            }
            if let Some(cands) = v.get("candidates").and_then(Value::as_array) {
                for c in cands {
                    if let Some(parts) = c
                        .get("content")
                        .and_then(|c| c.get("parts"))
                        .and_then(Value::as_array)
                    {
                        for p in parts {
                            let is_thought =
                                p.get("thought").and_then(Value::as_bool).unwrap_or(false);
                            if let Some(t) = p.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    if is_thought {
                                        out.push(StreamEvent::Reasoning(t.to_string()));
                                    } else {
                                        out.push(StreamEvent::Content(t.to_string()));
                                    }
                                }
                            }
                            if let Some(fc) = p.get("functionCall") {
                                let name = fc
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string();
                                let idx = self.next_call_idx;
                                self.next_call_idx += 1;
                                self.saw_tool_call = true;
                                let id = fc
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| {
                                        let seq = NEXT_GOOGLE_CALL_ID.fetch_add(1, Ordering::Relaxed);
                                        format!("call_{name}_{seq}")
                                    });
                                out.push(StreamEvent::ToolCallStart {
                                    index: idx,
                                    id,
                                    name,
                                });
                                if let Some(sig) = p.get("thoughtSignature").and_then(Value::as_str)
                                {
                                    if !sig.is_empty() {
                                        out.push(StreamEvent::ToolCallSignature {
                                            index: idx,
                                            signature: sig.to_string(),
                                        });
                                    }
                                }
                                let args = fc
                                    .get("args")
                                    .filter(|a| a.is_object())
                                    .map(|a| a.to_string())
                                    .unwrap_or_else(|| "{}".to_string());
                                out.push(StreamEvent::ToolCallArgs {
                                    index: idx,
                                    delta: args,
                                });
                            }
                        }
                    }
                    if let Some(fr) = c.get("finishReason").and_then(Value::as_str) {
                        self.finish_reason = Some(match fr {
                            "MAX_TOKENS" => "length".to_string(),
                            _ => "stop".to_string(),
                        });
                    }
                }
            }
        }
        out
    }
}

/// Parse one SSE frame statelessly (unit-test helper).
pub fn parse_gemini_frame(frame: &str) -> Vec<StreamEvent> {
    StreamState::default().parse_frame(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ToolCall;

    #[test]
    fn google_body_serializes_function_call_args_as_struct_never_string() {
        let history = vec![
            Message::system("Sys instruction"),
            Message::user("Read note.txt"),
            Message {
                role: "assistant".into(),
                content: String::new(),
                images: Vec::new(),
                reasoning_content: String::new(),
                tool_calls: vec![
                    ToolCall::new("c1", 0, "read_file", r#"{"path":"note.txt","limit":50}"#),
                    ToolCall::new("c2", 1, "list_files", "{bad json"),
                ],
                tool_call_id: None,
                ts: None,
            },
            Message::tool_result("c1", "hello"),
            Message::tool_result("c2", "a.rs"),
        ];
        let body = build_google_body(
            &history,
            &ChatOptions {
                tools: vec![ToolDef {
                    name: "read_file".into(),
                    description: "read".into(),
                    parameters: json!({
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "path": {"type": "string"},
                            "limit": {"type": "integer", "minimum": 1}
                        },
                        "required": ["path"]
                    }),
                }],
                ..Default::default()
            },
        );

        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 3);
        assert_eq!(contents[1]["role"], "model");
        let fc1 = &contents[1]["parts"][0]["functionCall"];
        assert!(fc1["args"].is_object(), "args must be a JSON object: {fc1}");
        assert_eq!(fc1["args"]["path"], "note.txt");
        assert_eq!(
            contents[1]["parts"][0]["thoughtSignature"],
            "skip_thought_signature_validator"
        );
        // Invalid/truncated JSON args safely degrade to `{}` instead of string.
        assert!(contents[1]["parts"][1]["functionCall"]["args"].is_object());
        // Consecutive tool results merge cleanly into one user turn with functionResponse.
        assert_eq!(contents[2]["role"], "user");
        assert_eq!(contents[2]["parts"][0]["functionResponse"]["name"], "read_file");
        assert_eq!(contents[2]["parts"][1]["functionResponse"]["name"], "list_files");
        // Schema sanitization strips unsupported keywords.
        let decl = &body["tools"][0]["functionDeclarations"][0];
        assert!(decl["parameters"].get("additionalProperties").is_none());
        assert!(decl["parameters"]["properties"]["limit"].get("minimum").is_none());
    }

    #[test]
    fn google_schema_sanitizes_type_arrays_numeric_enums_unions_and_formats() {
        let complex = ToolDef {
            name: "complex_mcp_tool".into(),
            description: "Complex MCP schema".into(),
            parameters: json!({
                "type": "object",
                "required": ["query", "scales", "missing_field"],
                "properties": {
                    "query": {
                        "type": ["string", "null"],
                        "format": "uri",
                        "description": "Target URL"
                    },
                    "scales": {
                        "type": "array",
                        "items": {
                            "type": "integer",
                            "enum": [50, 75, 100],
                            "description": "Zoom percentage"
                        }
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["fast", 2, null]
                    },
                    "optional_note": {
                        "description": "Optional note",
                        "anyOf": [
                            { "type": "string" },
                            { "type": "null" }
                        ]
                    },
                    "nested": {
                        "type": "object",
                        "properties": {
                            "rows": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "flag": { "type": ["boolean", "null"] },
                                        "when": { "type": "string", "format": "date-time" }
                                    }
                                }
                            }
                        }
                    }
                }
            }),
        };

        let body = build_google_body(
            &[Message::user("hi")],
            &ChatOptions {
                tools: vec![complex],
                ..Default::default()
            },
        );
        let p = &body["tools"][0]["functionDeclarations"][0]["parameters"];
        assert_eq!(p["type"], "object");

        // `type: ["string", "null"]` collapses to scalar string + nullable: true.
        assert_eq!(p["properties"]["query"]["type"], "string");
        assert_eq!(p["properties"]["query"]["nullable"], true);
        // Unsupported string format `uri` is stripped so Gemini doesn't reject it.
        assert!(p["properties"]["query"].get("format").is_none());

        // `enum: [50, 75, 100]` on integer items moves to description; `enum` is removed.
        let scale_items = &p["properties"]["scales"]["items"];
        assert_eq!(scale_items["type"], "integer");
        assert!(scale_items.get("enum").is_none());
        assert!(scale_items["description"]
            .as_str()
            .unwrap()
            .contains("50, 75, 100"));

        // String enum keeps only non-null stringified items.
        assert_eq!(p["properties"]["mode"]["enum"], json!(["fast", "2"]));
        assert_eq!(p["properties"]["mode"]["nullable"], true);

        // `anyOf: [{type: string}, {type: null}]` unwraps cleanly instead of becoming `object`.
        assert_eq!(p["properties"]["optional_note"]["type"], "string");
        assert_eq!(p["properties"]["optional_note"]["nullable"], true);
        assert_eq!(p["properties"]["optional_note"]["description"], "Optional note");

        // Deeply nested `["boolean", "null"]` collapses cleanly; valid `date-time` format stays.
        let nested_row_props = &p["properties"]["nested"]["properties"]["rows"]["items"]["properties"];
        assert_eq!(nested_row_props["flag"]["type"], "boolean");
        assert_eq!(nested_row_props["flag"]["nullable"], true);
        assert_eq!(nested_row_props["when"]["format"], "date-time");

        // Orphan required keys not present in `properties` are stripped.
        assert_eq!(p["required"], json!(["query", "scales"]));
    }

    #[test]
    fn parse_frame_extracts_reasoning_parallel_calls_and_thought_signature() {
        let frame = r#"data: {"candidates":[{"content":{"parts":[{"thought":true,"text":"plan..."},{"functionCall":{"name":"read_file","args":{"path":"a.rs"}},"thoughtSignature":"sig-xyz"},{"functionCall":{"name":"read_file","args":{"path":"b.rs"}}}]}}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":5,"totalTokenCount":15}}"#;
        let mut st = StreamState::default();
        let events = st.parse_frame(frame);
        assert!(st.saw_tool_call);
        assert!(matches!(&events[0], StreamEvent::Reasoning(s) if s == "plan..."));
        let id0 = match &events[1] {
            StreamEvent::ToolCallStart { index: 0, id, name } if name == "read_file" => id.clone(),
            other => panic!("unexpected event[1]: {other:?}"),
        };
        assert!(matches!(&events[2], StreamEvent::ToolCallSignature { index: 0, signature } if signature == "sig-xyz"));
        let id1 = match &events[4] {
            StreamEvent::ToolCallStart { index: 1, id, name } if name == "read_file" => id.clone(),
            other => panic!("unexpected event[4]: {other:?}"),
        };
        assert!(id0.starts_with("call_read_file_"));
        assert!(id1.starts_with("call_read_file_"));
        assert_ne!(id0, id1);

        // A second round with a fresh StreamState must never collide with round 1 IDs.
        let mut st2 = StreamState::default();
        let events2 = st2.parse_frame(frame);
        let id2 = match &events2[1] {
            StreamEvent::ToolCallStart { id, .. } => id.clone(),
            other => panic!("unexpected round-2 event: {other:?}"),
        };
        assert_ne!(id2, id0);
        assert_ne!(id2, id1);
    }

    #[test]
    fn maps_reasoning_effort_to_gemini_thinking_budget() {
        let msgs = vec![Message::user("hi")];
        let mut opts = ChatOptions {
            model_name: Some("gemini-2.5-flash".into()),
            effort: Some(ReasoningEffort::Low),
            ..Default::default()
        };
        let body_low = build_google_body(&msgs, &opts);
        assert_eq!(body_low["generationConfig"]["thinkingConfig"]["thinkingBudget"], 1024);

        opts.effort = Some(ReasoningEffort::None);
        let body_none = build_google_body(&msgs, &opts);
        assert_eq!(body_none["generationConfig"]["thinkingConfig"]["thinkingBudget"], 0);

        opts.model_name = Some("gemini-2.5-pro".into());
        let body_pro = build_google_body(&msgs, &opts);
        assert_eq!(body_pro["generationConfig"]["thinkingConfig"]["thinkingBudget"], 128);
    }
}
