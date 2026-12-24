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

