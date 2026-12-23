//! AI provider abstraction.
//!
//! Mima uses one active AI provider at a time (selected in Settings). All AI
//! features — translation, image OCR and save-field explanations — go through
//! [`ProviderHandler`]. Each backend implements the small [`ProviderBackend`]
//! trait; adding or removing a provider means adding/removing its backend
//! implementation and one entry in [`ProviderConfig::handler`], without
//! touching the translation, OCR, UI or MCP code.

use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiProvider {
    #[default]
    #[serde(rename = "ollama", alias = "Ollama")]
    Ollama,
    #[serde(rename = "opencode", alias = "OpenCode")]
    OpenCode,
    #[serde(rename = "claude", alias = "Claude", alias = "anthropic", alias = "Anthropic")]
    Claude,
}

impl AiProvider {
    pub fn id(self) -> &'static str {
        match self {
            AiProvider::Ollama => "ollama",
            AiProvider::OpenCode => "opencode",
            AiProvider::Claude => "claude",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AiProvider::Ollama => "Ollama",
            AiProvider::OpenCode => "OpenCode",
            AiProvider::Claude => "Claude",
        }
    }

    /// Lenient parser for settings files / MCP arguments.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "opencode" | "open-code" | "open_code" => AiProvider::OpenCode,
            "claude" | "anthropic" | "claude-api" | "anthropic-api" => AiProvider::Claude,
            _ => AiProvider::Ollama,
        }
    }
}

impl std::fmt::Display for AiProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Running OpenCode background service registration.
///
/// OpenCode writes this file to `~/.local/state/opencode/service.json`
/// (or `$XDG_STATE_HOME/opencode/service.json`). It includes the ephemeral
/// port and password for the local server.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OpenCodeService {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub pid: u32,
}

fn opencode_state_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("opencode"));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local").join("state").join("opencode"))
}

/// Find the local OpenCode service registration, preferring `service.json`.
/// Returns `None` when OpenCode has never been started on this machine.
pub fn discover_opencode_service() -> Option<OpenCodeService> {
    let dir = opencode_state_dir()?;
    let mut candidates: Vec<(u8, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "service.json" {
                candidates.push((0, entry.path()));
            } else if name.starts_with("service-") && name.ends_with(".json") {
                candidates.push((1, entry.path()));
            }
        }
    }
    candidates.sort_by_key(|(priority, _)| *priority);
    for (_, path) in candidates {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(service) = serde_json::from_str::<OpenCodeService>(&text) else {
            continue;
        };
        if !service.url.trim().is_empty() {
            return Some(service);
        }
    }
    None
}

/// One model offered by a provider.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProviderModel {
    /// Canonical id stored in settings: Ollama model name, or
    /// `providerID/modelID` for OpenCode.
    pub id: String,
    /// Human-readable model name.
    pub name: String,
    /// Provider id (`ollama` or an OpenCode provider such as `opencode-go`).
    pub provider: String,
    /// `Some(true/false)` when the provider reports image support.
    pub supports_vision: Option<bool>,
    /// Plan/tier hint for UI badges: `local`, `go`, or the provider id.
    #[serde(default)]
    pub tier: String,
    /// Input price per million tokens, when the provider reports pricing.
    #[serde(default)]
    pub input_cost: Option<f64>,
    /// Output price per million tokens, when the provider reports pricing.
    #[serde(default)]
    pub output_cost: Option<f64>,
}

/// Token counts reported by OpenCode's local session statistics.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageTokens {
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub reasoning: u64,
    #[serde(default)]
    pub cache_read: u64,
    #[serde(default)]
    pub cache_write: u64,
}

/// One reply from a provider plus token accounting when available.
#[derive(Clone, Debug, Default)]
pub struct ProviderReply {
    pub text: String,
    pub tokens: UsageTokens,
    /// True when token counts are estimated (OpenCode stateless requests do
    /// not return usage).
    pub estimated: bool,
}

impl UsageTokens {
    pub fn add(&mut self, other: &UsageTokens) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
    }
}

/// One usage meter (e.g. OpenCode Go rolling/weekly/monthly allowance).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageMeter {
    /// Percentage of the allowance already used (0..100).
    pub percent: f64,
    /// True when the provider reports the meter as rate-limited/exhausted.
    pub limited: bool,
    /// Unix milliseconds when the allowance resets, if known.
    pub resets_at_ms: Option<u64>,
}

impl UsageMeter {
    pub fn percent_left(&self) -> f64 {
        (100.0 - self.percent).clamp(0.0, 100.0)
    }
}

/// OpenCode Go rolling/weekly/monthly usage allowances.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GoUsage {
    pub rolling: UsageMeter,
    pub weekly: UsageMeter,
    pub monthly: UsageMeter,
}

/// Console spending budget (when the location is signed in to a Console
/// workspace that exposes budgets).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageBudget {
    pub id: String,
    pub limit_usd: f64,
    pub spent_usd: f64,
    pub resets_at_ms: Option<u64>,
    pub models: Vec<String>,
    pub scope: String,
    pub per: String,
}

/// Per-model token usage from OpenCode's local session statistics.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ModelUsageSummary {
    pub provider_id: String,
    pub model_id: String,
    pub steps: u64,
    pub tokens: UsageTokens,
    pub cost: f64,
}

/// Usage info shown for the active provider in Settings.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProviderUsage {
    /// OpenCode Go allowance meters (rolling/weekly/monthly), if available.
    pub go: Option<GoUsage>,
    /// Console workspace name, if signed in to Console.
    pub workspace_name: Option<String>,
    /// Console usage dashboard URL, if signed in to Console.
    pub usage_url: Option<String>,
    /// Console spending budgets, if available.
    pub budgets: Vec<UsageBudget>,
    /// Totals from OpenCode's local session statistics.
    pub session_tokens: Option<UsageTokens>,
    pub session_cost: Option<f64>,
    pub session_count: Option<u64>,
    /// Usage for the currently selected model from local session statistics.
    pub selected_model: Option<ModelUsageSummary>,
    /// Extra explanation when some usage source is unavailable.
    pub note: Option<String>,
}

impl ProviderUsage {
    /// Returns a user-facing message when OpenCode Go reports that a rolling,
    /// weekly or monthly allowance is exhausted, so Mima can refuse to start
    /// new work against it.
    pub fn go_limit_message(&self) -> Option<String> {
        let go = self.go.as_ref()?;
        let mut limited = Vec::new();
        for (label, meter) in [
            ("rolling", &go.rolling),
            ("weekly", &go.weekly),
            ("monthly", &go.monthly),
        ] {
            if meter.limited || meter.percent >= 100.0 {
                let reset = meter
                    .resets_at_ms
                    .map(format_unix_ms_utc)
                    .map(|t| format!(", resets {t}"))
                    .unwrap_or_default();
                limited.push(format!("{label} {:.0}%{reset}", meter.percent));
            }
        }
        if limited.is_empty() {
            None
        } else {
            Some(format!(
                "OpenCode Go usage limit reached ({}). Wait for it to reset or switch model/provider in Settings.",
                limited.join(" · ")
            ))
        }
    }
}

/// Format Unix milliseconds as `YYYY-MM-DD HH:MM UTC`.
pub fn format_unix_ms_utc(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86400);
    let day_secs = secs.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    let hour = day_secs / 3600;
    let minute = (day_secs % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day)
}

fn parse_rfc3339_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    let second: i64 = s.get(17..19)?.parse().ok()?;
    let mut rest = s.get(19..)?;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits = stripped
            .char_indices()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map(|(i, _)| i + 1)
            .unwrap_or(0);
        rest = stripped.get(digits..)?;
    }
    let mut offset_secs = 0i64;
    if !(rest.is_empty() || rest.eq_ignore_ascii_case("z")) {
        let sign = if rest.starts_with('-') { -1i64 } else { 1i64 };
        let tz = rest.trim_start_matches(['+', '-']);
        let (oh, om) = tz.split_once(':')?;
        offset_secs = sign * (oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60);
    }
    let secs = days_from_civil(year, month, day) * 86400
        + hour * 3600
        + minute * 60
        + second
        - offset_secs;
    Some((secs.max(0) as u64).saturating_mul(1000))
}

fn parse_reset_ms(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(n) = value.as_u64() {
        return Some(if n < 10_000_000_000 { n.saturating_mul(1000) } else { n });
    }
    if let Some(n) = value.as_f64() {
        let n = n.max(0.0) as u64;
        return Some(if n < 10_000_000_000 { n.saturating_mul(1000) } else { n });
    }
    value.as_str().and_then(parse_rfc3339_ms)
}

fn estimate_tokens(text: &str) -> u64 {
    let mut ascii = 0u64;
    let mut other = 0u64;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii = ascii.saturating_add(1);
        } else {
            other = other.saturating_add(1);
        }
    }
    ((ascii as f64 / 4.0) + (other as f64 * 0.8)).ceil() as u64
}

fn parse_reply_usage(value: &Value) -> Option<UsageTokens> {
    let input = value
        .get("input")
        .or_else(|| value.get("input_tokens"))
        .or_else(|| value.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let output = value
        .get("output")
        .or_else(|| value.get("output_tokens"))
        .or_else(|| value.get("completion_tokens"))
        .and_then(Value::as_u64);
    match (input, output) {
        (None, None) => None,
        _ => Some(UsageTokens {
            input: input.unwrap_or(0),
            output: output.unwrap_or(0),
            reasoning: value.get("reasoning").and_then(Value::as_u64).unwrap_or(0),
            ..Default::default()
        }),
    }
}

/// Raw provider settings as persisted by the app.
#[derive(Clone, Debug)]
pub struct ProviderConfig {
    pub provider: AiProvider,
    /// Ollama base URL, or OpenCode server URL. Empty for OpenCode means
    /// "use the local background service".
    pub endpoint: String,
    /// OpenCode server password (Basic auth username is `opencode`).
    /// Empty means "read from the local OpenCode service registration".
    pub password: String,
    /// Ollama model name, or `providerID/modelID` for OpenCode.
    pub model: String,
}

impl ProviderConfig {
    pub fn ollama(endpoint: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: AiProvider::Ollama,
            endpoint: endpoint.into(),
            password: String::new(),
            model: model.into(),
        }
    }

    pub fn opencode(
        endpoint: impl Into<String>,
        password: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider: AiProvider::OpenCode,
            endpoint: endpoint.into(),
            password: password.into(),
            model: model.into(),
        }
    }

    pub fn claude(
        endpoint: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider: AiProvider::Claude,
            endpoint: endpoint.into(),
            password: api_key.into(),
            model: model.into(),
        }
    }

    /// Resolve the active provider into a ready-to-use handler.
    ///
    /// This is the single place that maps a provider id to its backend
    /// implementation. Future providers (for example a generic
    /// OpenAI-compatible API) plug in here.
    pub fn handler(&self) -> ProviderHandler {
        match self.provider {
            AiProvider::Ollama => {
                let endpoint = if self.endpoint.trim().is_empty() {
                    "http://127.0.0.1:11434".to_string()
                } else {
                    normalize_endpoint(&self.endpoint)
                };
                let backend = Box::new(OllamaBackend {
                    endpoint: endpoint.clone(),
                });
                ProviderHandler {
                    provider: AiProvider::Ollama,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
            AiProvider::OpenCode => {
                let explicit_endpoint = !self.endpoint.trim().is_empty();
                let service = discover_opencode_service();
                let endpoint = if explicit_endpoint {
                    self.endpoint.clone()
                } else {
                    service
                        .as_ref()
                        .map(|s| s.url.clone())
                        .unwrap_or_else(|| "http://127.0.0.1:49374".into())
                };
                let endpoint = normalize_endpoint(&endpoint);
                let mut password = self.password.clone();
                if password.trim().is_empty() {
                    if let Some(service) = service {
                        if !explicit_endpoint
                            || normalize_endpoint(&service.url) == endpoint
                        {
                            password = service.password;
                        }
                    }
                }
                let backend = Box::new(OpenCodeBackend {
                    endpoint: endpoint.clone(),
                    password,
                });
                ProviderHandler {
                    provider: AiProvider::OpenCode,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
            AiProvider::Claude => {
                let endpoint = if self.endpoint.trim().is_empty() {
                    "https://api.anthropic.com".to_string()
                } else {
                    normalize_endpoint(&self.endpoint)
                };
                let backend = Box::new(ClaudeBackend {
                    endpoint: endpoint.clone(),
                    api_key: self.password.clone(),
                });
                ProviderHandler {
                    provider: AiProvider::Claude,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
        }
    }

    // Convenience delegates so callers can keep working with a config value
    // while the actual protocol implementation stays in its backend.
    pub fn health(&self) -> Result<String> {
        self.handler().health()
    }

    pub fn list_models(&self) -> Result<Vec<ProviderModel>> {
        self.handler().list_models()
    }

    pub fn require_vision(&self) -> Result<()> {
        self.handler().require_vision()
    }

    pub fn chat_text_reply(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        self.handler()
            .chat_text(system, user, temperature, num_predict, think)
    }

    pub fn chat_text(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<String> {
        Ok(self
            .chat_text_reply(system, user, temperature, num_predict, think)?
            .text)
    }

    pub fn chat_image_reply(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        self.handler()
            .chat_image(client, prompt, image_bytes, temperature, num_predict)
    }

    pub fn chat_image(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<String> {
        Ok(self
            .chat_image_reply(client, prompt, image_bytes, temperature, num_predict)?
            .text)
    }

    /// Fetch usage/limit info for the active provider (empty for providers
    /// without a usage API).
    pub fn usage(&self) -> Result<ProviderUsage> {
        self.handler().usage()
    }
}

fn normalize_endpoint(endpoint: &str) -> String {
    endpoint.trim().trim_end_matches('/').to_string()
}

/// Active, resolved provider handler. Every AI feature goes through this.
pub struct ProviderHandler {
    pub provider: AiProvider,
    pub endpoint: String,
    pub model: String,
    backend: Box<dyn ProviderBackend>,
}

impl ProviderHandler {
    pub fn health(&self) -> Result<String> {
        self.backend.health()
    }

    pub fn list_models(&self) -> Result<Vec<ProviderModel>> {
        self.backend.list_models()
    }

    pub fn require_vision(&self) -> Result<()> {
        self.backend.require_vision(&self.model)
    }

    pub fn chat_text(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        self.backend.chat_text(
            &self.model,
            system,
            user,
            temperature,
            num_predict,
            think,
        )
    }

    pub fn chat_image(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        self.backend
            .chat_image(client, &self.model, prompt, image_bytes, temperature, num_predict)
    }

    pub fn usage(&self) -> Result<ProviderUsage> {
        self.backend.usage(&self.model)
    }
}

/// One AI backend implementation.
pub trait ProviderBackend: Send + Sync {
    fn health(&self) -> Result<String>;
    fn list_models(&self) -> Result<Vec<ProviderModel>>;
    fn require_vision(&self, model: &str) -> Result<()>;
    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply>;
    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply>;
    fn usage(&self, _model: &str) -> Result<ProviderUsage> {
        Ok(ProviderUsage::default())
    }
}

fn http_client(timeout_secs: u64) -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()?)
}

fn unreachable_or_other(provider: AiProvider, endpoint: &str, err: reqwest::Error) -> anyhow::Error {
    if err.is_connect() || err.is_timeout() {
        anyhow::Error::new(ProviderUnreachable {
            provider,
            url: endpoint.to_string(),
            detail: err.to_string(),
        })
    } else {
        anyhow!("{} request failed: {err}", provider.label())
    }
}

fn status_error(label: &str, status: reqwest::StatusCode, body: &str, limit: usize) -> anyhow::Error {
    let snippet: String = body.chars().take(limit).collect();
    anyhow!("{label} {status}: {snippet}")
}

fn short_preview(text: &str, max_chars: usize) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let trimmed = one_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn format_retry_duration(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 86400 {
        format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
    } else if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

// ─── Ollama backend ──────────────────────────────────────────────────────

struct OllamaBackend {
    endpoint: String,
}

#[derive(Serialize)]
struct OllamaChatMessage {
    role: String,
    content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<String>,
}

#[derive(Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<OllamaChatMessage>,
    stream: bool,
    think: bool,
    options: Value,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    message: OllamaChatMessageRes,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
}

#[derive(Deserialize)]
struct OllamaChatMessageRes {
    #[serde(default)]
    content: String,
}

impl OllamaBackend {
    fn url(&self, path: &str) -> String {
        format!("{}{}", self.endpoint, path)
    }

    fn send(&self, req: RequestBuilder) -> Result<Response> {
        let url = self.endpoint.clone();
        req.send()
            .map_err(|e| unreachable_or_other(AiProvider::Ollama, &url, e))
    }

    fn parse_chat_response(resp: Response) -> Result<ProviderReply> {
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            return Err(status_error("Ollama", status, &body, 400));
        }
        let body: OllamaChatResponse = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Ollama /api/chat: {e}"))?;
        Ok(ProviderReply {
            text: body.message.content,
            tokens: UsageTokens {
                input: body.prompt_eval_count,
                output: body.eval_count,
                ..Default::default()
            },
            estimated: false,
        })
    }

    fn chat(&self, timeout_secs: u64, request: OllamaChatRequest) -> Result<ProviderReply> {
        let client = http_client(timeout_secs)?;
        let resp = self.send(client.post(self.url("/api/chat")).json(&request))?;
        Self::parse_chat_response(resp)
    }
}

impl ProviderBackend for OllamaBackend {
    fn health(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct VersionResponse {
            #[serde(default)]
            version: String,
        }
        let client = http_client(5)?;
        let resp = self.send(client.get(self.url("/api/version")))?;
        if !resp.status().is_success() {
            bail!("Ollama returned {}", resp.status());
        }
        let body: VersionResponse = resp.json()?;
        Ok(body.version)
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        #[derive(Deserialize)]
        struct TagsModel {
            name: String,
        }
        #[derive(Deserialize)]
        struct TagsResponse {
            #[serde(default)]
            models: Vec<TagsModel>,
        }
        let client = http_client(60)?;
        let resp = self.send(client.get(self.url("/api/tags")))?;
        if !resp.status().is_success() {
            bail!("Ollama returned {}", resp.status());
        }
        let body: TagsResponse = resp.json()?;
        let mut models: Vec<ProviderModel> = body
            .models
            .into_iter()
            .map(|m| ProviderModel {
                id: m.name.clone(),
                name: m.name,
                provider: "ollama".into(),
                supports_vision: None,
                tier: "local".into(),
                input_cost: None,
                output_cost: None,
            })
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        let model = model.trim();
        if model.is_empty() {
            bail!("Select an Ollama vision model in Settings first.");
        }
        let client = http_client(60)?;
        let resp = self.send(
            client
                .post(self.url("/api/show"))
                .json(&json!({ "model": model })),
        )?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            let lower = body.to_ascii_lowercase();
            if status.as_u16() == 404 || lower.contains("not found") {
                bail!(
                    "Model \"{model}\" is not installed in Ollama at {}. Pull it with `ollama pull {model}` or choose another model in Settings.",
                    self.endpoint
                );
            }
            return Err(status_error("Ollama", status, &body, 300));
        }
        let show: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Ollama /api/show: {e}"))?;
        if !show_supports_vision(&show) {
            bail!(
                "Model \"{model}\" does not support vision, so it cannot read text from images. Choose a vision-capable model in Settings (for example a LLaVA, Qwen-VL or llama3.2-vision model)."
            );
        }
        Ok(())
    }

    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        let request = OllamaChatRequest {
            model: model.to_string(),
            messages: vec![
                OllamaChatMessage {
                    role: "system".into(),
                    content: system.to_string(),
                    images: Vec::new(),
                },
                OllamaChatMessage {
                    role: "user".into(),
                    content: user.to_string(),
                    images: Vec::new(),
                },
            ],
            stream: false,
            think,
            options: json!({
                "temperature": temperature,
                "num_predict": num_predict,
            }),
        };
        self.chat(600, request)
    }

    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let request = OllamaChatRequest {
            model: model.to_string(),
            messages: vec![OllamaChatMessage {
                role: "user".into(),
                content: prompt.to_string(),
                images: vec![encoded],
            }],
            stream: false,
            think: false,
            options: json!({
                "temperature": temperature,
                "num_predict": num_predict,
            }),
        };
        let resp = self.send(client.post(self.url("/api/chat")).json(&request))?;
        Self::parse_chat_response(resp)
    }
}

// ─── OpenCode backend ────────────────────────────────────────────────────

struct OpenCodeBackend {
    endpoint: String,
    password: String,
}

impl OpenCodeBackend {
    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        if self.password.is_empty() {
            req
        } else {
            req.basic_auth("opencode", Some(self.password.clone()))
        }
    }

    fn request(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response> {
        let url = format!("{}{}", self.endpoint, path);
        let mut req = self.auth(client.request(method, &url));
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req
            .send()
            .map_err(|e| unreachable_or_other(AiProvider::OpenCode, &self.endpoint, e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            if status.as_u16() == 401 {
                bail!(
                    "OpenCode authentication failed at {} — check the OpenCode password in Settings",
                    self.endpoint
                );
            }
            if let Ok(value) = serde_json::from_str::<Value>(&body) {
                if let Some(message) = value.get("message").and_then(Value::as_str) {
                    let inner_status = value.get("status").and_then(Value::as_u64);
                    let reason = value.get("reason").and_then(Value::as_str);
                    if status.as_u16() == 429
                        || inner_status == Some(429)
                        || reason == Some("rate_limit")
                    {
                        let retry = value
                            .get("retryAfterMs")
                            .and_then(Value::as_u64)
                            .map(format_retry_duration)
                            .map(|t| format!(" (retry in {t})"))
                            .unwrap_or_default();
                        bail!("OpenCode rate limit: {message}{retry}");
                    }
                    bail!("OpenCode {status}: {message}");
                }
            }
            return Err(status_error("OpenCode", status, &body, 400));
        }
        Ok(resp)
    }

    fn parse_model_ref(model: &str) -> Result<(String, String)> {
        let model = model.trim();
        if model.is_empty() {
            bail!("Select an OpenCode model in Settings first.");
        }
        let (provider, id) = model
            .split_once('/')
            .filter(|(p, m)| !p.is_empty() && !m.is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "OpenCode model \"{model}\" must use the provider/model format (for example opencode-go/deepseek-v4.1-flash)."
                )
            })?;
        if provider.eq_ignore_ascii_case("opencode") {
            bail!(
                "OpenCode free models (`opencode/*`) only work in the OpenCode CLI app and are not available through the API/server. Select an `opencode-go/*` model or another configured provider in Settings."
            );
        }
        Ok((provider.to_string(), id.to_string()))
    }

    fn try_json(&self, client: &Client, path: &str) -> Result<Value> {
        let resp = self.request(client, Method::GET, path, None)?;
        resp.json::<Value>()
            .map_err(|e| anyhow!("Unexpected response from OpenCode {path}: {e}"))
    }

    /// Fetch the Go plan meters directly from OpenCode's gateway using the
    /// stored `opencode-go` credential. The local `/api/experimental/usage/limits`
    /// endpoint only returns Go usage when signed in to a Console workspace, so
    /// API-key users need this fallback. Falls back to the `opencode`
    /// credential when it carries an org/console metadata entry.
    fn fetch_go_usage_external(&self, client: &Client) -> Option<GoUsage> {
        let creds = self.try_json(client, "/api/credential").ok()?;
        let entries = creds.get("data")?.as_array()?;
        let mut candidates: Vec<&Value> = Vec::new();
        for integration in ["opencode-go", "opencode"] {
            if let Some(entry) = entries.iter().find(|entry| {
                entry.get("integrationID").and_then(Value::as_str) == Some(integration)
                    && entry.get("active").and_then(Value::as_bool).unwrap_or(true)
                    && entry
                        .get("value")
                        .and_then(|v| v.get("type"))
                        .and_then(Value::as_str)
                        == Some("key")
                    && entry
                        .get("value")
                        .and_then(|v| v.get("key"))
                        .and_then(Value::as_str)
                        .map(|k| !k.is_empty())
                        .unwrap_or(false)
            }) {
                candidates.push(entry);
            }
        }
        for entry in candidates {
            let value = entry.get("value")?;
            let Some(key) = value.get("key").and_then(Value::as_str) else {
                continue;
            };
            let metadata = value.get("metadata");
            let server = metadata
                .and_then(|m| m.get("server"))
                .and_then(Value::as_str)
                .unwrap_or("https://opencode.ai/console");
            let origin = url_origin(server);
            let url = format!("{origin}/zen/go/v1/usage");
            let mut req = client.get(&url).bearer_auth(key);
            if let Some(org) = metadata
                .and_then(|m| m.get("orgID"))
                .and_then(Value::as_str)
            {
                req = req.header("x-opencode-org-id", org);
            }
            let Ok(resp) = req.send() else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(body) = resp.json::<Value>() else {
                continue;
            };
            if let Some(usage) = body.get("usage").and_then(parse_go_usage) {
                return Some(usage);
            }
        }
        None
    }
}

fn url_origin(url: &str) -> String {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        let host = rest.split('/').next().unwrap_or(rest);
        format!("{scheme}://{host}")
    } else {
        "https://opencode.ai".to_string()
    }
}

fn parse_usage_meter(value: &Value) -> Option<UsageMeter> {
    let percent = value.get("percent").and_then(Value::as_f64)?;
    let limited = value
        .get("limited")
        .and_then(Value::as_bool)
        .or_else(|| {
            value
                .get("status")
                .and_then(Value::as_str)
                .map(|s| !s.eq_ignore_ascii_case("ok"))
        })
        .unwrap_or(false)
        || percent >= 100.0;
    Some(UsageMeter {
        percent: percent.clamp(0.0, 100.0),
        limited,
        resets_at_ms: parse_reset_ms(value.get("resetsAt")),
    })
}

fn parse_go_usage(value: &Value) -> Option<GoUsage> {
    Some(GoUsage {
        rolling: parse_usage_meter(value.get("rolling")?)?,
        weekly: parse_usage_meter(value.get("weekly")?)?,
        monthly: parse_usage_meter(value.get("monthly")?)?,
    })
}

fn parse_tokens(value: Option<&Value>) -> UsageTokens {
    let Some(value) = value else {
        return UsageTokens::default();
    };
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let cache = value.get("cache");
    UsageTokens {
        input: count("input"),
        output: count("output"),
        reasoning: count("reasoning"),
        cache_read: cache
            .and_then(|c| c.get("read"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_write: cache
            .and_then(|c| c.get("write"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

fn parse_session_model_usage(stats: &Value, model: &str) -> Option<ModelUsageSummary> {
    let (provider_id, model_id) = model.trim().split_once('/')?;
    let models = stats.get("data")?.get("models")?.as_array()?;
    let mut found = false;
    let mut summary = ModelUsageSummary {
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        ..Default::default()
    };
    for entry in models {
        let m = entry.get("model")?;
        if m.get("providerID").and_then(Value::as_str) != Some(provider_id)
            || m.get("id").and_then(Value::as_str) != Some(model_id)
        {
            continue;
        }
        found = true;
        summary.steps = summary
            .steps
            .saturating_add(entry.get("steps").and_then(Value::as_u64).unwrap_or(0));
        summary.tokens.add(&parse_tokens(entry.get("tokens")));
        summary.cost += entry.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
    }
    found.then_some(summary)
}

fn parse_budgets(data: &Value) -> Vec<UsageBudget> {
    let Some(items) = data.get("budgets").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|b| UsageBudget {
            id: b
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            limit_usd: b.get("limit").and_then(Value::as_f64).unwrap_or(0.0),
            spent_usd: b.get("spent").and_then(Value::as_f64).unwrap_or(0.0),
            resets_at_ms: parse_reset_ms(b.get("resetsAt")),
            models: b
                .get("models")
                .and_then(Value::as_array)
                .map(|models| {
                    models
                        .iter()
                        .filter_map(|m| {
                            m.get("name")
                                .or_else(|| m.get("modelID"))
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            scope: b
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            per: b.get("per").and_then(Value::as_str).unwrap_or("").to_string(),
        })
        .collect()
}

impl ProviderBackend for OpenCodeBackend {
    fn health(&self) -> Result<String> {
        let client = http_client(10)?;
        let resp = self.request(&client, Method::GET, "/api/info", None)?;
        #[derive(Deserialize)]
        struct InfoResponse {
            #[serde(default)]
            version: String,
        }
        let body = resp
            .json::<InfoResponse>()
            .map_err(|e| anyhow!("Unexpected response from OpenCode /api/info: {e}"))?;
        Ok(body.version)
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        #[derive(Deserialize, Default)]
        struct Capabilities {
            #[serde(default)]
            input: Vec<String>,
        }
        #[derive(Deserialize)]
        struct OpenCodeCost {
            #[serde(default)]
            input: f64,
            #[serde(default)]
            output: f64,
        }
        #[derive(Deserialize)]
        struct OpenCodeModel {
            id: String,
            #[serde(rename = "providerID", default)]
            provider_id: String,
            #[serde(default)]
            name: String,
            #[serde(default = "default_true")]
            enabled: bool,
            #[serde(default)]
            capabilities: Capabilities,
            #[serde(default)]
            cost: Vec<OpenCodeCost>,
        }
        fn default_true() -> bool {
            true
        }
        #[derive(Deserialize)]
        struct ModelsResponse {
            #[serde(default)]
            data: Vec<OpenCodeModel>,
        }
        let client = http_client(10)?;
        let resp = self.request(&client, Method::GET, "/api/model", None)?;
        let body: ModelsResponse = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode /api/model: {e}"))?;
        let mut models: Vec<ProviderModel> = body
            .data
            .into_iter()
            .filter(|m| m.enabled)
            .filter_map(|m| {
                let provider = if m.provider_id.is_empty() {
                    "opencode".to_string()
                } else {
                    m.provider_id.clone()
                };
                // Free `opencode/*` models are CLI-app only and cannot be
                // called through the API/server, so don't offer them here.
                if provider.eq_ignore_ascii_case("opencode") {
                    return None;
                }
                let id = if m.provider_id.is_empty() {
                    m.id.clone()
                } else {
                    format!("{}/{}", m.provider_id, m.id)
                };
                let vision = m
                    .capabilities
                    .input
                    .iter()
                    .any(|kind| kind.eq_ignore_ascii_case("image"));
                let tier = match provider.as_str() {
                    "opencode-go" => "go",
                    other => other,
                }
                .to_string();
                let input_cost = m.cost.first().map(|c| c.input);
                let output_cost = m.cost.first().map(|c| c.output);
                Some(ProviderModel {
                    name: if m.name.is_empty() {
                        id.clone()
                    } else {
                        m.name
                    },
                    id,
                    provider,
                    supports_vision: Some(vision),
                    tier,
                    input_cost,
                    output_cost,
                })
            })
            .collect();
        models.sort_by(|a, b| a.provider.cmp(&b.provider).then(a.id.cmp(&b.id)));
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let wanted = format!("{provider_id}/{model_id}");
        let models = self.list_models()?;
        let Some(found) = models.iter().find(|m| m.id == wanted) else {
            bail!(
                "Model \"{wanted}\" is not available in OpenCode at {}. Select another model in Settings.",
                self.endpoint
            );
        };
        if found.supports_vision == Some(false) {
            bail!(
                "Model \"{wanted}\" does not support image input, so it cannot read text from images. Choose a vision-capable OpenCode model in Settings."
            );
        }
        Ok(())
    }

    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        _temperature: f32,
        _num_predict: u32,
        _think: bool,
    ) -> Result<ProviderReply> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let client = http_client(600)?;
        let prompt = if system.trim().is_empty() {
            user.to_string()
        } else {
            format!("{system}\n\n---\n\n{user}")
        };
        let prompt_estimate = estimate_tokens(&prompt);
        let body = json!({
            "prompt": prompt,
            "model": {
                "id": model_id,
                "providerID": provider_id,
            },
        });
        let resp = self.request(
            &client,
            Method::POST,
            "/api/experimental/generate/text",
            Some(&body),
        )?;
        let value: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode generate/text: {e}"))?;
        let data = value.get("data");
        let text = data
            .and_then(|d| d.get("text"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow!("OpenCode response did not contain data.text"))?;
        // OpenCode's stateless response has no usage object today; use it if
        // a future server adds one, otherwise record a clearly-marked estimate.
        if let Some(tokens) = data.and_then(|d| d.get("usage")).and_then(parse_reply_usage) {
            Ok(ProviderReply {
                text,
                tokens,
                estimated: false,
            })
        } else {
            Ok(ProviderReply {
                text: text.clone(),
                tokens: UsageTokens {
                    input: prompt_estimate,
                    output: estimate_tokens(&text),
                    ..Default::default()
                },
                estimated: true,
            })
        }
    }

    /// OpenCode's stateless generate endpoint is text-only. For images we use
    /// a temporary session with every tool permission denied, attach the image
    /// as a data URL, wait for the reply, read the assistant text, and delete
    /// the session. Deny-all keeps untrusted game image text away from tools.
    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        _temperature: f32,
        _num_predict: u32,
    ) -> Result<ProviderReply> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let created = self.request(
            client,
            Method::POST,
            "/api/session",
            Some(&json!({
                "title": "Mima image text OCR",
                "model": {
                    "id": model_id,
                    "providerID": provider_id,
                },
                "permissions": [
                    { "action": "*", "resource": "*", "effect": "deny" }
                ],
            })),
        )?;
        let created: Value = created
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode session create: {e}"))?;
        let session_id = created
            .get("data")
            .and_then(|d| d.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("OpenCode session create response did not contain an id"))?
            .to_string();

        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let result = (|| -> Result<ProviderReply> {
            let image_uri = format!("data:image/png;base64,{encoded}");
            self.request(
                client,
                Method::POST,
                &format!("/api/session/{session_id}/prompt"),
                Some(&json!({
                    "text": prompt,
                    "files": [{ "uri": image_uri, "name": "image.png" }],
                })),
            )?;
            self.request(
                client,
                Method::POST,
                &format!("/api/experimental/session/{session_id}/wait"),
                Some(&json!({})),
            )?;
            let messages = self.request(
                client,
                Method::GET,
                &format!("/api/session/{session_id}/message?order=asc"),
                None,
            )?;
            let messages: Value = messages.json().map_err(|e| {
                anyhow!("Unexpected response from OpenCode session messages: {e}")
            })?;
            let found = messages
                .get("data")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().rev().find_map(|item| {
                        if item.get("type").and_then(Value::as_str) != Some("assistant") {
                            return None;
                        }
                        let parts: Vec<String> = item
                            .get("content")
                            .and_then(Value::as_array)
                            .map(|parts| {
                                parts
                                    .iter()
                                    .filter_map(|part| {
                                        if part.get("type").and_then(Value::as_str) == Some("text")
                                        {
                                            part.get("text")
                                                .and_then(Value::as_str)
                                                .map(str::to_string)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if parts.is_empty() {
                            None
                        } else {
                            Some((parts.join("\n"), parse_tokens(item.get("tokens"))))
                        }
                    })
                });
            let (text, tokens) = found.ok_or_else(|| {
                anyhow!("OpenCode returned no assistant text from the vision model")
            })?;
            Ok(ProviderReply {
                text,
                tokens,
                estimated: false,
            })
        })();

        let _ = self
            .request(
                client,
                Method::DELETE,
                &format!("/api/session/{session_id}"),
                None,
            )
            .map(|_| ());
        result
    }

    fn usage(&self, model: &str) -> Result<ProviderUsage> {
        let client = http_client(15)?;
        let mut out = ProviderUsage::default();
        let mut notes: Vec<String> = Vec::new();
        let mut limits_error: Option<String> = None;

        match self.try_json(&client, "/api/experimental/usage/limits") {
            Ok(value) => {
                if let Some(data) = value.get("data").filter(|d| !d.is_null()) {
                    if let Some(workspace) = data.get("workspace") {
                        out.workspace_name = workspace
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        out.usage_url = workspace
                            .get("usageURL")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                    }
                    if let Some(go) = data.get("go").and_then(parse_go_usage) {
                        out.go = Some(go);
                    }
                    out.budgets = parse_budgets(data);
                }
            }
            Err(e) => limits_error = Some(e.to_string()),
        }

        // Go API-key users have no Console metadata on the local limits route;
        // query the gateway usage endpoint directly with the stored Go key.
        if out.go.is_none() {
            if let Some(go) = self.fetch_go_usage_external(&client) {
                out.go = Some(go);
            }
        }

        match self.try_json(&client, "/api/experimental/session/stats") {
            Ok(stats) => {
                if let Some(data) = stats.get("data") {
                    out.session_tokens = Some(parse_tokens(data.get("tokens")));
                    out.session_cost = data.get("cost").and_then(Value::as_f64);
                    out.session_count = data.get("sessions").and_then(Value::as_u64);
                    out.selected_model = parse_session_model_usage(&stats, model);
                }
            }
            Err(e) => notes.push(format!("Session token stats unavailable: {e}")),
        }

        if out.go.is_none() {
            match limits_error {
                Some(e) => notes.push(format!(
                    "OpenCode Go usage unavailable: {e} (OpenCode Go requires a Go subscription/credential; free `opencode/*` models are CLI-only)"
                )),
                None => notes.push(
                    "OpenCode Go usage unavailable — no OpenCode Go credential on this server (free `opencode/*` models are CLI-only)".into(),
                ),
            }
        }
        if !notes.is_empty() {
            out.note = Some(notes.join(" · "));
        }
        Ok(out)
    }
}

// ─── Claude (Anthropic) backend ────────────────────────────────────────

/// Anthropic's Messages API accepts image input on Claude 3 and newer models;
/// only retired Claude 1/2/Instant ids are text-only.
fn claude_model_supports_vision(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    !(id.starts_with("claude-1")
        || id.starts_with("claude-2")
        || id.starts_with("claude-instant"))
}

struct ClaudeBackend {
    endpoint: String,
    api_key: String,
}

impl ClaudeBackend {
    fn ensure_key(&self) -> Result<()> {
        if self.api_key.trim().is_empty() {
            bail!("Claude API key is not set — enter it in Settings.");
        }
        Ok(())
    }

    fn request(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response> {
        self.ensure_key()?;
        let url = format!("{}{}", self.endpoint, path);
        let mut req = client
            .request(method, &url)
            .header("x-api-key", self.api_key.trim())
            .header("anthropic-version", "2023-06-01");
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req
            .send()
            .map_err(|e| unreachable_or_other(AiProvider::Claude, &self.endpoint, e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<f64>().ok());
            let body = resp.text().unwrap_or_default();
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| short_preview(&body, 400));
            if status.as_u16() == 401 {
                bail!(
                    "Claude authentication failed at {} — check the API key in Settings",
                    self.endpoint
                );
            }
            if status.as_u16() == 429 {
                let retry = retry_after
                    .map(|s| format_retry_duration((s.max(0.0) * 1000.0) as u64))
                    .map(|t| format!(" (retry in {t})"))
                    .unwrap_or_default();
                bail!("Claude rate limit: {message}{retry}");
            }
            bail!("Claude {status}: {message}");
        }
        Ok(resp)
    }

    fn parse_reply(resp: Response) -> Result<ProviderReply> {
        let value: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Claude /v1/messages: {e}"))?;
        let mut parts = Vec::new();
        let mut refusal: Option<String> = None;
        if let Some(content) = value.get("content").and_then(Value::as_array) {
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            parts.push(text.to_string());
                        }
                    }
                    Some("refusal") => {
                        refusal = Some(
                            block
                                .get("refusal")
                                .or_else(|| block.get("text"))
                                .and_then(Value::as_str)
                                .unwrap_or("request refused")
                                .to_string(),
                        );
                    }
                    _ => {}
                }
            }
        }
        if let Some(refusal) = refusal {
            bail!("Claude content policy refusal: {refusal}");
        }
        let text = parts.join("\n");
        if value.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
            let reason = if text.trim().is_empty() {
                "request refused".to_string()
            } else {
                short_preview(&text, 240)
            };
            bail!("Claude content policy refusal: {reason}");
        }
        let usage = value.get("usage");
        let count = |key: &str| {
            usage
                .and_then(|u| u.get(key))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        Ok(ProviderReply {
            text,
            tokens: UsageTokens {
                input: count("input_tokens"),
                output: count("output_tokens"),
                reasoning: 0,
                cache_read: count("cache_read_input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
            },
            estimated: false,
        })
    }

    fn message_request(
        &self,
        client: &Client,
        model: &str,
        system: Option<&str>,
        content: Value,
        max_tokens: u32,
    ) -> Result<ProviderReply> {
        let mut body = serde_json::Map::new();
        body.insert("model".into(), json!(model));
        body.insert("max_tokens".into(), json!(max_tokens.max(1)));
        // Newer Claude models reject the `temperature` parameter as deprecated,
        // so omit it and use the API default for all models.
        if let Some(system) = system.filter(|s| !s.trim().is_empty()) {
            body.insert("system".into(), json!(system));
        }
        body.insert(
            "messages".into(),
            json!([{ "role": "user", "content": content }]),
        );
        let resp = self.request(
            client,
            Method::POST,
            "/v1/messages",
            Some(&Value::Object(body)),
        )?;
        Self::parse_reply(resp)
    }
}

impl ProviderBackend for ClaudeBackend {
    fn health(&self) -> Result<String> {
        let client = http_client(10)?;
        self.request(&client, Method::GET, "/v1/models?limit=1", None)?;
        Ok("Claude API".into())
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        let client = http_client(20)?;
        let mut models = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut after: Option<String> = None;
        for _ in 0..20 {
            let path = match &after {
                Some(after) => format!("/v1/models?limit=1000&after_id={after}"),
                None => "/v1/models?limit=1000".to_string(),
            };
            let resp = self.request(&client, Method::GET, &path, None)?;
            let value: Value = resp
                .json()
                .map_err(|e| anyhow!("Unexpected response from Claude /v1/models: {e}"))?;
            if let Some(data) = value.get("data").and_then(Value::as_array) {
                for item in data {
                    let Some(id) = item.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if id.trim().is_empty() || !seen.insert(id.to_string()) {
                        continue;
                    }
                    let name = item
                        .get("display_name")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string();
                    models.push(ProviderModel {
                        id: id.to_string(),
                        name,
                        provider: "claude".into(),
                        supports_vision: Some(claude_model_supports_vision(id)),
                        tier: "claude".into(),
                        input_cost: None,
                        output_cost: None,
                    });
                }
            }
            let has_more = value
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let last_id = value
                .get("last_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            match (has_more, last_id) {
                (true, Some(last_id)) if last_id != after.clone().unwrap_or_default() => {
                    after = Some(last_id);
                }
                _ => break,
            }
        }
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        if model.trim().is_empty() {
            bail!("Select a Claude model in Settings first.");
        }
        if !claude_model_supports_vision(model) {
            bail!(
                "Model \"{model}\" does not support image input, so it cannot read text from images. Choose a vision-capable Claude model in Settings."
            );
        }
        Ok(())
    }

    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        _temperature: f32,
        num_predict: u32,
        _think: bool,
    ) -> Result<ProviderReply> {
        let client = http_client(600)?;
        self.message_request(
            &client,
            model,
            Some(system),
            json!(user),
            num_predict,
        )
    }

    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        _temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let content = json!([
            {
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": "image/png",
                    "data": encoded,
                }
            },
            { "type": "text", "text": prompt }
        ]);
        self.message_request(
            client,
            model,
            None,
            content,
            num_predict,
        )
    }
}

/// The provider host could not be reached at all (as opposed to the model
/// returning a bad answer). Returned by [`ProviderHandler::chat_text`] so a
/// translation run can abort instead of retrying every remaining batch
/// against a dead backend.
#[derive(Debug)]
pub struct ProviderUnreachable {
    pub provider: AiProvider,
    pub url: String,
    pub detail: String,
}

impl std::fmt::Display for ProviderUnreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.provider {
            AiProvider::Ollama => write!(
                f,
                "Ollama is not reachable at {} — start it with `ollama serve`",
                self.url
            ),
            AiProvider::OpenCode => write!(
                f,
                "OpenCode is not reachable at {} — start it with `opencode serve`",
                self.url
            ),
            AiProvider::Claude => write!(
                f,
                "Claude is not reachable at {} — check the network and API base URL",
                self.url
            ),
        }
    }
}

impl std::error::Error for ProviderUnreachable {}

/// Parse the Ollama `/api/show` response to determine whether the model can
/// accept images. Recent Ollama versions report a `capabilities` array; older
/// ones expose a vision projector / clip metadata.
pub(crate) fn show_supports_vision(show: &Value) -> bool {
    if let Some(caps) = show.get("capabilities").and_then(|v| v.as_array()) {
        if !caps.is_empty() {
            return caps
                .iter()
                .filter_map(|v| v.as_str())
                .any(|c| c.eq_ignore_ascii_case("vision"));
        }
    }
    if let Some(proj) = show.get("projector_info") {
        if !proj.is_null() {
            return true;
        }
    }
    if let Some(info) = show.get("model_info").and_then(|v| v.as_object()) {
        if info.keys().any(|k| {
            let lower = k.to_ascii_lowercase();
            lower.starts_with("clip.") || lower.contains("vision")
        }) {
            return true;
        }
    }
    if let Some(details) = show.get("details") {
        if let Some(family) = details.get("family").and_then(|v| v.as_str()) {
            let family = family.to_ascii_lowercase();
            if family.contains("vision")
                || family.contains("llava")
                || family.contains("clip")
                || family == "mllama"
            {
                return true;
            }
        }
        if let Some(families) = details.get("families").and_then(|v| v.as_array()) {
            if families.iter().filter_map(|v| v.as_str()).any(|f| {
                let f = f.to_ascii_lowercase();
                f.contains("vision") || f.contains("clip") || f == "mllama"
            }) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vision_from_capabilities() {
        let show = json!({
            "capabilities": ["completion", "vision", "tools"]
        });
        assert!(show_supports_vision(&show));
    }

    #[test]
    fn rejects_text_only_capabilities() {
        let show = json!({
            "capabilities": ["completion", "tools"],
            "model_info": {"clip.has_vision_encoder": false}
        });
        assert!(!show_supports_vision(&show));
    }

    #[test]
    fn falls_back_to_projector_for_older_ollama() {
        let show = json!({
            "projector_info": {"architecture": "clip"}
        });
        assert!(show_supports_vision(&show));

        let show = json!({
            "model_info": {"clip.has_vision_encoder": true}
        });
        assert!(show_supports_vision(&show));

        let show = json!({"model_info": {"general.architecture": "llama"}});
        assert!(!show_supports_vision(&show));
    }

    #[test]
    fn parses_provider_and_model_ref() {
        let (provider, model) =
            OpenCodeBackend::parse_model_ref("opencode-go/deepseek-v4.1-flash").unwrap();
        assert_eq!(provider, "opencode-go");
        assert_eq!(model, "deepseek-v4.1-flash");

        assert!(OpenCodeBackend::parse_model_ref("deepseek-v4.1-flash").is_err());
        let cli_only = OpenCodeBackend::parse_model_ref("opencode/muse-ember-1.1-free")
            .unwrap_err()
            .to_string();
        assert!(cli_only.contains("CLI"), "{cli_only}");
    }

    #[test]
    fn handler_picks_active_backend() {
        let ollama = ProviderConfig::ollama("http://127.0.0.1:11434/", "gemma4:12b").handler();
        assert_eq!(ollama.provider, AiProvider::Ollama);
        assert_eq!(ollama.endpoint, "http://127.0.0.1:11434");
        assert_eq!(ollama.model, "gemma4:12b");

        let opencode = ProviderConfig::opencode("http://127.0.0.1:49374/", "secret", "opencode-go/deepseek-v4.1-flash").handler();
        assert_eq!(opencode.provider, AiProvider::OpenCode);
        assert_eq!(opencode.endpoint, "http://127.0.0.1:49374");
        assert_eq!(opencode.model, "opencode-go/deepseek-v4.1-flash");

        let claude = ProviderConfig::claude("https://api.anthropic.com/", "sk-test", "claude-sonnet-4-5").handler();
        assert_eq!(claude.provider, AiProvider::Claude);
        assert_eq!(claude.endpoint, "https://api.anthropic.com");
        assert_eq!(claude.model, "claude-sonnet-4-5");
    }

    #[test]
    fn claude_mock_roundtrip() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let server = std::thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut tmp) else { break };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let headers = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                            for line in headers.lines() {
                                if let Some(v) = line.strip_prefix("content-length:") {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(end) = header_end {
                        if buf.len() >= end + content_length {
                            break;
                        }
                    }
                }
                let Some(end) = header_end else { continue };
                let head = String::from_utf8_lossy(&buf[..end - 4]).to_string();
                let first = head.lines().next().unwrap_or("");
                let path = first.split_whitespace().nth(1).unwrap_or("");
                let auth_ok = head
                    .to_ascii_lowercase()
                    .contains("\r\nx-api-key: test-key");
                let (status, response, extra_headers) = if !auth_ok {
                    (
                        "401 Unauthorized",
                        json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
                        "",
                    )
                } else if path.starts_with("/v1/models") {
                    (
                        "200 OK",
                        json!({
                            "data": [{
                                "id": "claude-sonnet-4-5",
                                "display_name": "Claude Sonnet 4.5",
                                "type": "model"
                            }],
                            "has_more": false,
                            "last_id": "claude-sonnet-4-5"
                        }),
                        "",
                    )
                } else if path == "/v1/messages" {
                    let body = &buf[end..(end + content_length).min(buf.len())];
                    let request: Value =
                        serde_json::from_slice(body).unwrap_or(Value::Null);
                    let request_text = request.to_string();
                    let is_image = request
                        .pointer("/messages/0/content")
                        .map(|c| c.is_array())
                        .unwrap_or(false);
                    if request.get("temperature").is_some() {
                        (
                            "400 Bad Request",
                            json!({
                                "type": "error",
                                "error": {
                                    "type": "invalid_request_error",
                                    "message": "'temperature' is deprecated for this model."
                                }
                            }),
                            "",
                        )
                    } else if request_text.contains("RATE_MARKER") {
                        (
                            "429 Too Many Requests",
                            json!({
                                "type": "error",
                                "error": {
                                    "type": "rate_limit_error",
                                    "message": "Number of requests has exceeded your rate limit."
                                }
                            }),
                            "Retry-After: 7\r\n",
                        )
                    } else if request_text.contains("REFUSAL_MARKER") {
                        (
                            "200 OK",
                            json!({
                                "id": "msg_test",
                                "type": "message",
                                "role": "assistant",
                                "content": [{"type": "text", "text": "no"}],
                                "stop_reason": "refusal",
                                "usage": {"input_tokens": 5, "output_tokens": 1}
                            }),
                            "",
                        )
                    } else {
                        let (text, input, output) = if is_image {
                            ("img-ok", 20, 4)
                        } else {
                            ("txt-ok", 11, 5)
                        };
                        (
                            "200 OK",
                            json!({
                                "id": "msg_test",
                                "type": "message",
                                "role": "assistant",
                                "content": [{"type": "text", "text": text}],
                                "stop_reason": "end_turn",
                                "usage": {
                                    "input_tokens": input,
                                    "output_tokens": output,
                                    "cache_read_input_tokens": 2,
                                    "cache_creation_input_tokens": 3
                                }
                            }),
                            "",
                        )
                    }
                } else {
                    ("404 Not Found", json!({"error": {"message": "not found"}}), "")
                };
                let body = response.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let cfg = ProviderConfig::claude(
            format!("http://{addr}/"),
            "test-key",
            "claude-sonnet-4-5",
        );
        let handler = cfg.handler();
        assert_eq!(handler.health().unwrap(), "Claude API");
        let models = handler.list_models().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "claude-sonnet-4-5");
        assert_eq!(models[0].tier, "claude");
        assert_eq!(models[0].supports_vision, Some(true));

        let reply = handler
            .chat_text("You translate.", "Hello", 0.2, 128, false)
            .unwrap();
        assert_eq!(reply.text, "txt-ok");
        assert_eq!(reply.tokens.input, 11);
        assert_eq!(reply.tokens.output, 5);
        assert_eq!(reply.tokens.cache_read, 2);
        assert_eq!(reply.tokens.cache_write, 3);
        assert!(!reply.estimated);

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let image = handler
            .chat_image(&client, "Read image.", b"fake-png", 0.1, 64)
            .unwrap();
        assert_eq!(image.text, "img-ok");
        assert_eq!(image.tokens.input, 20);
        assert_eq!(image.tokens.output, 4);

        let limit = handler
            .chat_text("You translate.", "RATE_MARKER", 0.2, 128, false)
            .unwrap_err()
            .to_string();
        assert!(limit.contains("Claude rate limit"), "{limit}");
        assert!(limit.contains("exceeded your rate limit"), "{limit}");
        assert!(limit.contains("retry in 7s"), "{limit}");

        let refusal = handler
            .chat_text("You translate.", "REFUSAL_MARKER", 0.2, 128, false)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("Claude content policy refusal"), "{refusal}");

        assert!(claude_model_supports_vision("claude-sonnet-4-5"));
        assert!(!claude_model_supports_vision("claude-2.1"));

        stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(addr);
        let _ = server.join();
    }

    #[test]
    fn parses_go_usage_meters_and_reset_times() {
        let meter = parse_usage_meter(&json!({
            "status": "rate-limited",
            "percent": 100,
            "resetsAt": "2026-12-23T18:31:52.000Z"
        }))
        .unwrap();
        assert!(meter.limited);
        assert_eq!(meter.percent_left(), 0.0);
        assert_eq!(
            meter.resets_at_ms.map(format_unix_ms_utc).as_deref(),
            Some("2026-12-23 18:31 UTC")
        );

        let go = parse_go_usage(&json!({
            "rolling": {"status": "ok", "percent": 4, "resetsAt": "2026-12-23T18:31:52.000Z"},
            "weekly": {"status": "ok", "percent": 28, "resetsAt": 1798416000000u64},
            "monthly": {"status": "rate-limited", "percent": 100, "resetsAt": 1800107489000u64}
        }))
        .unwrap();
        assert!(!go.rolling.limited);
        assert_eq!(go.rolling.percent_left(), 96.0);
        assert!(go.monthly.limited);
        let usage = ProviderUsage {
            go: Some(go),
            ..Default::default()
        };
        let message = usage.go_limit_message().unwrap();
        assert!(message.contains("monthly 100%"));
    }

    #[test]
    fn provider_serde_roundtrip_and_parse() {
        assert_eq!(AiProvider::default(), AiProvider::Ollama);
        assert_eq!(AiProvider::parse("OpenCode"), AiProvider::OpenCode);
        assert_eq!(AiProvider::parse("ollama"), AiProvider::Ollama);
        assert_eq!(AiProvider::parse("Anthropic"), AiProvider::Claude);
        let encoded = serde_json::to_string(&AiProvider::OpenCode).unwrap();
        assert_eq!(encoded, "\"opencode\"");
        let decoded: AiProvider = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, AiProvider::OpenCode);
        let encoded = serde_json::to_string(&AiProvider::Claude).unwrap();
        assert_eq!(encoded, "\"claude\"");
        let decoded: AiProvider = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, AiProvider::Claude);
    }
}
