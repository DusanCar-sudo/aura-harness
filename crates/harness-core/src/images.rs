//! Native Image Generation & Editing Engine.
//!
//! Routes both text-to-image (`generate_image`) and image-to-image editing
//! (`edit_image`) across:
//! - Local **SDXS-512** (`http://127.0.0.1:8190`, zero-cost CPU/GPU via
//!   `stable-diffusion.cpp` `/v1/images/generations` & `/sdapi/v1/img2img`)
//! - **Gemini Image** (`gemini-2.5-flash-image` via `generateContent`)
//! - **OpenAI Image** (`gpt-image-1` / `dall-e-3` via `/v1/images/generations`)
//! - **Custom OpenAI-compatible** endpoint (ComfyUI / Automatic1111 / Flux)
//!
//! Outputs save to `<config_dir>/generated-images/` (or `$AURA_IMAGES_DIR`)
//! with JSON sidecars for the Image Studio gallery & chat re-attachment.

use crate::error::{Error, Result};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const IMAGE_GEN_TIMEOUT: Duration = Duration::from_secs(120);
pub const DEFAULT_LOCAL_SDXS_URL: &str = "http://127.0.0.1:8190";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ImageBackend {
    /// Local stable-diffusion.cpp SDXS-512 server at `127.0.0.1:8190` (no API key).
    #[default]
    LocalSdxs,
    /// Google Gemini native image generation & editing (`gemini-2.5-flash-image`).
    GeminiImage,
    /// OpenAI `/v1/images/generations` (`gpt-image-1`).
    OpenAiImage,
    /// Custom OpenAI-compatible image endpoint.
    CustomEndpoint {
        url: String,
        #[serde(default)]
        model: String,
    },
}

impl ImageBackend {
    pub fn label(&self) -> &'static str {
        match self {
            ImageBackend::LocalSdxs => "Local SDXS-512 (:8190)",
            ImageBackend::GeminiImage => "Gemini Image",
            ImageBackend::OpenAiImage => "OpenAI gpt-image-1",
            ImageBackend::CustomEndpoint { .. } => "Custom Endpoint",
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            ImageBackend::LocalSdxs => "LOCAL",
            ImageBackend::GeminiImage => "GEMINI",
            ImageBackend::OpenAiImage => "OPENAI",
            ImageBackend::CustomEndpoint { .. } => "CUSTOM",
        }
    }

    pub fn from_name(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gemini" | "google" | "imagen" | "gemini-image" => ImageBackend::GeminiImage,
            "openai" | "gpt-image-1" | "dall-e-3" | "dalle" => ImageBackend::OpenAiImage,
            other if other.starts_with("http://") || other.starts_with("https://") => {
                ImageBackend::CustomEndpoint {
                    url: s.trim().to_string(),
                    model: String::new(),
                }
            }
            _ => ImageBackend::LocalSdxs,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageRequest {
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub strength: f32,
    pub source_image: Option<PathBuf>,
    pub backend: ImageBackend,
}

impl Default for ImageRequest {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            negative_prompt: String::new(),
            width: 512,
            height: 512,
            strength: 0.65,
            source_image: None,
            backend: ImageBackend::LocalSdxs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedImageRecord {
    pub id: String,
    pub path: PathBuf,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    pub backend: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub source_path: Option<PathBuf>,
}

pub fn images_dir() -> PathBuf {
    if let Ok(v) = std::env::var("AURA_IMAGES_DIR") {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    crate::config::config_dir().join("generated-images")
}

/// List all generated images in `<images_dir>` newest-first.
pub fn list_generated_images() -> Vec<GeneratedImageRecord> {
    let dir = images_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "webp")) {
            continue;
        }
        let sidecar = path.with_extension("json");
        if let Ok(raw) = std::fs::read_to_string(&sidecar) {
            if let Ok(mut rec) = serde_json::from_str::<GeneratedImageRecord>(&raw) {
                rec.path = path.clone();
                records.push(rec);
                continue;
            }
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        let created = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(Utc::now);
        records.push(GeneratedImageRecord {
            id: stem.clone(),
            path,
            prompt: stem,
            negative_prompt: String::new(),
            backend: "Imported".into(),
            width: 512,
            height: 512,
            duration_ms: 0,
            created_at: created,
            source_path: None,
        });
    }
    records.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    records
}

pub fn delete_generated_image(path: &Path) -> Result<()> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    let sidecar = path.with_extension("json");
    if sidecar.exists() {
        let _ = std::fs::remove_file(sidecar);
    }
    Ok(())
}

/// Check if the local SDXS-512 server at `127.0.0.1:8190` is reachable right now.
pub async fn probe_local_sdxs(http: &reqwest::Client) -> bool {
    let url = format!("{DEFAULT_LOCAL_SDXS_URL}/v1/models");
    match tokio::time::timeout(Duration::from_secs(2), http.get(&url).send()).await {
        Ok(Ok(resp)) => resp.status().is_success() || resp.status().as_u16() == 404,
        _ => false,
    }
}

/// Start or stop the user systemd unit `local-image.service`.
pub async fn control_local_sdxs_service(start: bool) -> Result<String> {
    let verb = if start { "start" } else { "stop" };
    let out = tokio::process::Command::new("systemctl")
        .args(["--user", verb, "local-image.service"])
        .output()
        .await
        .map_err(|e| Error::Invalid(format!("systemctl: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(Error::Invalid(if err.is_empty() {
            format!("systemctl --user {verb} local-image.service failed")
        } else {
            err
        }));
    }
    Ok(if start {
        "Started local-image.service (:8190)".into()
    } else {
        "Stopped local-image.service (RAM released)".into()
    })
}

/// Parse `WIDTHxHEIGHT` strings (e.g. `"1024x576"`), clamped to safe bounds.
pub fn parse_size(size: &str) -> (u32, u32) {
    if let Some((w, h)) = size.trim().to_ascii_lowercase().split_once('x') {
        if let (Ok(wv), Ok(hv)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
            return (wv.clamp(128, 2048), hv.clamp(128, 2048));
        }
    }
    (512, 512)
}

/// Generate a new image or edit an existing source image, saving PNG + JSON sidecar.
pub async fn generate_or_edit(
    http: &reqwest::Client,
    req: &ImageRequest,
) -> Result<GeneratedImageRecord> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err(Error::Invalid("image prompt must not be empty".into()));
    }
    let start = Instant::now();
    let bytes = match &req.backend {
        ImageBackend::LocalSdxs => run_local_sdxs(http, req).await?,
        ImageBackend::GeminiImage => run_gemini_image(http, req).await?,
        ImageBackend::OpenAiImage => {
            let key = crate::config::load_api_key_named("OPENAI_API_KEY")
                .ok_or_else(|| Error::Invalid("OPENAI_API_KEY not configured".into()))?;
            run_openai_compat(
                http,
                "https://api.openai.com/v1",
                Some(&key),
                "gpt-image-1",
                req,
            )
            .await?
        }
        ImageBackend::CustomEndpoint { url, model } => {
            let base = url.trim().trim_end_matches('/');
            if base.is_empty() {
                return Err(Error::Invalid("custom image endpoint URL is empty".into()));
            }
            let m = if model.trim().is_empty() {
                "stable-diffusion"
            } else {
                model.trim()
            };
            run_openai_compat(http, base, None, m, req).await?
        }
    };

    let dir = images_dir();
    std::fs::create_dir_all(&dir)?;
    let now = Utc::now();
    let slug = slug_from_prompt(prompt);
    let id = format!("{}-{}", now.format("%Y%m%d-%H%M%S"), slug);
    let img_path = dir.join(format!("{id}.png"));
    std::fs::write(&img_path, &bytes)?;

    let rec = GeneratedImageRecord {
        id,
        path: img_path.clone(),
        prompt: prompt.to_string(),
        negative_prompt: req.negative_prompt.trim().to_string(),
        backend: req.backend.label().to_string(),
        width: req.width,
        height: req.height,
        duration_ms: start.elapsed().as_millis() as u64,
        created_at: now,
        source_path: req.source_image.clone(),
    };
    let sidecar = img_path.with_extension("json");
    if let Ok(json) = serde_json::to_string_pretty(&rec) {
        let _ = std::fs::write(sidecar, json);
    }
    Ok(rec)
}

async fn run_local_sdxs(http: &reqwest::Client, req: &ImageRequest) -> Result<Vec<u8>> {
    // Auto-start local-image.service if stopped on Linux systemd hosts.
    if !probe_local_sdxs(http).await {
        let _ = control_local_sdxs_service(true).await;
        for _ in 0..16 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if probe_local_sdxs(http).await {
                break;
            }
        }
    }
    if let Some(src) = &req.source_image {
        let raw = tokio::fs::read(src)
            .await
            .map_err(|e| Error::Invalid(format!("read source image {}: {e}", src.display())))?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        let url = format!("{DEFAULT_LOCAL_SDXS_URL}/sdapi/v1/img2img");
        let body = serde_json::json!({
            "init_images": [b64],
            "prompt": req.prompt.trim(),
            "negative_prompt": req.negative_prompt.trim(),
            "width": req.width,
            "height": req.height,
            "denoising_strength": req.strength.clamp(0.1, 0.98),
            "steps": 1,
            "cfg_scale": 1.0,
        });
        let resp = tokio::time::timeout(IMAGE_GEN_TIMEOUT, http.post(&url).json(&body).send())
            .await
            .map_err(|_| Error::Invalid("local SDXS img2img timed out".into()))?
            .map_err(|e| Error::Invalid(format!("local SDXS ({url}): {e}")))?;
        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .map_err(|e| Error::Invalid(format!("SDXS img2img response: {e}")))?;
        if !status.is_success() {
            return Err(Error::Invalid(format!("SDXS img2img HTTP {}: {val}", status.as_u16())));
        }
        let img_b64 = val
            .pointer("/images/0")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Invalid("SDXS img2img returned no image data".into()))?;
        decode_base64_image(img_b64)
    } else {
        let url = format!("{DEFAULT_LOCAL_SDXS_URL}/v1/images/generations");
        let body = serde_json::json!({
            "prompt": req.prompt.trim(),
            "n": 1,
            "size": format!("{}x{}", req.width, req.height),
            "output_format": "png",
        });
        let resp = tokio::time::timeout(IMAGE_GEN_TIMEOUT, http.post(&url).json(&body).send())
            .await
            .map_err(|_| Error::Invalid("local SDXS generation timed out".into()))?
            .map_err(|e| {
                Error::Invalid(format!(
                    "local SDXS ({url}) unreachable — click Start local-image or check `systemctl --user status local-image.service`: {e}"
                ))
            })?;
        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .map_err(|e| Error::Invalid(format!("SDXS JSON response: {e}")))?;
        if !status.is_success() {
            return Err(Error::Invalid(format!("SDXS HTTP {}: {val}", status.as_u16())));
        }
        extract_openai_image_bytes(http, &val).await
    }
}

async fn run_gemini_image(http: &reqwest::Client, req: &ImageRequest) -> Result<Vec<u8>> {
    let key = crate::config::load_api_key_named("GEMINI_API_KEY")
        .or_else(|| crate::config::load_api_key_named("GOOGLE_API_KEY"))
        .ok_or_else(|| Error::Invalid("GEMINI_API_KEY / GOOGLE_API_KEY not configured".into()))?;
    let mut parts = vec![serde_json::json!({ "text": req.prompt.trim() })];
    if let Some(src) = &req.source_image {
        let raw = tokio::fs::read(src)
            .await
            .map_err(|e| Error::Invalid(format!("read source image {}: {e}", src.display())))?;
        let mime = guess_mime(src);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        parts.push(serde_json::json!({
            "inline_data": {
                "mime_type": mime,
                "data": b64,
            }
        }));
    }
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image:generateContent?key={key}"
    );
    let body = serde_json::json!({
        "contents": [{ "parts": parts }],
        "generationConfig": {
            "responseModalities": ["IMAGE", "TEXT"]
        }
    });
    let resp = tokio::time::timeout(IMAGE_GEN_TIMEOUT, http.post(&url).json(&body).send())
        .await
        .map_err(|_| Error::Invalid("Gemini image generation timed out".into()))?
        .map_err(|e| Error::Invalid(format!("Gemini image API: {e}")))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| Error::Invalid(format!("Gemini image response: {e}")))?;
    if !status.is_success() {
        return Err(Error::Invalid(format!("Gemini HTTP {}: {val}", status.as_u16())));
    }
    if let Some(parts) = val.pointer("/candidates/0/content/parts").and_then(Value::as_array) {
        for p in parts {
            if let Some(data) = p
                .pointer("/inlineData/data")
                .or_else(|| p.pointer("/inline_data/data"))
                .and_then(Value::as_str)
            {
                return decode_base64_image(data);
            }
        }
    }
    Err(Error::Invalid("Gemini response did not contain image bytes".into()))
}

async fn run_openai_compat(
    http: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    req: &ImageRequest,
) -> Result<Vec<u8>> {
    let endpoint = if base_url.ends_with("/images/generations") {
        base_url.to_string()
    } else {
        format!("{base_url}/images/generations")
    };
    let mut builder = http.post(&endpoint).json(&serde_json::json!({
        "model": model,
        "prompt": req.prompt.trim(),
        "n": 1,
        "size": format!("{}x{}", req.width, req.height),
        "response_format": "b64_json",
    }));
    if let Some(k) = api_key {
        builder = builder.bearer_auth(k);
    }
    let resp = tokio::time::timeout(IMAGE_GEN_TIMEOUT, builder.send())
        .await
        .map_err(|_| Error::Invalid("image API timed out".into()))?
        .map_err(|e| Error::Invalid(format!("image API ({endpoint}): {e}")))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| Error::Invalid(format!("image API JSON: {e}")))?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "image API HTTP {}: {val}",
            status.as_u16()
        )));
    }
    extract_openai_image_bytes(http, &val).await
}

async fn extract_openai_image_bytes(http: &reqwest::Client, val: &Value) -> Result<Vec<u8>> {
    if let Some(b64) = val.pointer("/data/0/b64_json").and_then(Value::as_str) {
        return decode_base64_image(b64);
    }
    if let Some(url) = val.pointer("/data/0/url").and_then(Value::as_str) {
        let resp = http
            .get(url)
            .send()
            .await
            .map_err(|e| Error::Invalid(format!("download generated image: {e}")))?;
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| Error::Invalid(format!("read image bytes: {e}")))?;
        return Ok(bytes.to_vec());
    }
    Err(Error::Invalid("image response contained neither b64_json nor url".into()))
}

fn decode_base64_image(raw: &str) -> Result<Vec<u8>> {
    let trimmed = raw
        .trim()
        .split_once(",")
        .map(|(_, b)| b)
        .unwrap_or(raw.trim());
    base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|e| Error::Invalid(format!("base64 decode image: {e}")))
}

fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/png",
    }
}

fn slug_from_prompt(prompt: &str) -> String {
    let mut out = String::new();
    for ch in prompt.chars().take(28) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "render".into()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes_and_backend_names_cleanly() {
        assert_eq!(parse_size("1024x576"), (1024, 576));
        assert_eq!(parse_size("bad"), (512, 512));
        assert_eq!(parse_size("99999x10"), (2048, 128));
        assert_eq!(ImageBackend::from_name("local"), ImageBackend::LocalSdxs);
        assert_eq!(ImageBackend::from_name("gemini"), ImageBackend::GeminiImage);
        assert_eq!(ImageBackend::from_name("openai"), ImageBackend::OpenAiImage);
        assert!(matches!(
            ImageBackend::from_name("http://127.0.0.1:7860/v1"),
            ImageBackend::CustomEndpoint { .. }
        ));
    }

    #[test]
    fn gallery_lists_sidecar_records_and_deletes_cleanly() {
        let _lock = crate::env_lock::guard();
        let dir = std::env::temp_dir().join(format!("aura-images-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("AURA_IMAGES_DIR", &dir);

        let png = dir.join("sample.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
        let rec = GeneratedImageRecord {
            id: "sample".into(),
            path: png.clone(),
            prompt: "Minimalist studio icon".into(),
            negative_prompt: String::new(),
            backend: "Local SDXS-512 (:8190)".into(),
            width: 512,
            height: 512,
            duration_ms: 4200,
            created_at: Utc::now(),
            source_path: None,
        };
        std::fs::write(png.with_extension("json"), serde_json::to_string(&rec).unwrap()).unwrap();

        let listed = list_generated_images();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].prompt, "Minimalist studio icon");

        delete_generated_image(&png).unwrap();
        assert!(list_generated_images().is_empty());

        std::env::remove_var("AURA_IMAGES_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
