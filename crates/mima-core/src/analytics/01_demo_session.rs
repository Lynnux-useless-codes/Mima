/// Process-local switch for ephemeral `--demo` sessions. Demo runs must not
/// add synthetic entries to the user's real local analytics history.
static DEMO_SESSION: AtomicBool = AtomicBool::new(false);

pub fn set_demo_mode(enabled: bool) {
    DEMO_SESSION.store(enabled, Ordering::Relaxed);
}

/// One local analytics event. Translation batches log strings + tokens; image
/// applies log one image; OCR/explanation requests log token usage.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AnalyticsEvent {
    /// Unix timestamp in milliseconds.
    #[serde(default)]
    pub ts: u64,
    /// `translate`, `image_text`, `ocr`, `image_apply`, `save_explain`, ...
    #[serde(default)]
    pub operation: String,
    #[serde(default)]
    pub strings: u64,
    #[serde(default)]
    pub images: u64,
    #[serde(default)]
    pub tokens: UsageTokens,
    /// True when token counts were estimated (OpenCode stateless requests do
    /// not return usage).
    #[serde(default)]
    pub tokens_estimated: bool,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub project_name: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn analytics_path() -> Option<PathBuf> {
    Some(crate::config_dir()?.join("analytics.jsonl"))
}

/// Local analytics collection toggle (`analytics_enabled` in settings.json,
/// default true).
pub fn analytics_enabled() -> bool {
    let Some(path) = crate::config_dir().map(|dir| dir.join("settings.json")) else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return true;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return true;
    };
    value
        .get("analytics_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Append one event to the local analytics log. Does nothing when analytics
/// is disabled or the config directory is unavailable.
pub fn record_analytics_event(mut event: AnalyticsEvent) {
    if DEMO_SESSION.load(Ordering::Relaxed) || !analytics_enabled() {
        return;
    }
    if event.ts == 0 {
        event.ts = now_ms();
    }
    let Some(path) = analytics_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(line) = serde_json::to_string(&event) else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Read all locally recorded events, skipping malformed lines.
pub fn load_analytics_events() -> Vec<AnalyticsEvent> {
    let Some(path) = analytics_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            serde_json::from_str::<AnalyticsEvent>(line).ok()
        })
        .filter(|event| event.ts > 0)
        .collect()
}

/// Delete the local analytics log.
pub fn clear_analytics() -> std::io::Result<()> {
    let Some(path) = analytics_path() else {
        return Ok(());
    };
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalyticsPeriod {
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
    AllTime,
}

impl AnalyticsPeriod {
    pub fn label(self) -> &'static str {
        match self {
            AnalyticsPeriod::Hourly => "Hourly",
            AnalyticsPeriod::Daily => "Daily",
            AnalyticsPeriod::Weekly => "Weekly",
            AnalyticsPeriod::Monthly => "Monthly",
            AnalyticsPeriod::Yearly => "Yearly",
            AnalyticsPeriod::AllTime => "All time",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            AnalyticsPeriod::Hourly => "Last 24 hours",
            AnalyticsPeriod::Daily => "Last 30 days",
            AnalyticsPeriod::Weekly => "Last 12 weeks",
            AnalyticsPeriod::Monthly => "Last 12 months",
            AnalyticsPeriod::Yearly => "All years",
            AnalyticsPeriod::AllTime => "Lifetime totals",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AnalyticsTotals {
    pub events: u64,
    pub strings: u64,
    pub images: u64,
    pub tokens: UsageTokens,
    /// True if any token count contributing to this total was estimated.
    pub tokens_estimated: bool,
}

impl AnalyticsTotals {
    pub fn add_event(&mut self, event: &AnalyticsEvent) {
        self.events = self.events.saturating_add(1);
        self.strings = self.strings.saturating_add(event.strings);
        self.images = self.images.saturating_add(event.images);
        let has_tokens = event.tokens.input > 0
            || event.tokens.output > 0
            || event.tokens.reasoning > 0
            || event.tokens.cache_read > 0
            || event.tokens.cache_write > 0;
        self.tokens.add(&event.tokens);
        if has_tokens && event.tokens_estimated {
            self.tokens_estimated = true;
        }
    }

    pub fn input_tokens(&self) -> u64 {
        self.tokens.input
    }

    pub fn output_tokens(&self) -> u64 {
        self.tokens.output.saturating_add(self.tokens.reasoning)
    }

    pub fn total_tokens(&self) -> u64 {
        self.input_tokens().saturating_add(self.output_tokens())
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnalyticsBucket {
    pub key: String,
    pub label: String,
    pub totals: AnalyticsTotals,
}

#[derive(Clone, Debug, Default)]
pub struct ProviderModelAnalytics {
    pub provider: String,
    pub model: String,
    pub totals: AnalyticsTotals,
    pub last_ts: u64,
}

#[derive(Clone, Debug, Default)]
pub struct OperationAnalytics {
    pub operation: String,
    pub totals: AnalyticsTotals,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectAnalytics {
    pub project_id: String,
    pub project_name: String,
    pub project_path: String,
    pub totals: AnalyticsTotals,
    pub last_ts: u64,
}

#[derive(Clone, Debug, Default)]
pub struct AnalyticsReport {
    pub period: AnalyticsPeriod,
    pub project_filter: Option<String>,
    pub buckets: Vec<AnalyticsBucket>,
    pub totals: AnalyticsTotals,
    pub models: Vec<ProviderModelAnalytics>,
    pub operations: Vec<OperationAnalytics>,
}

impl Default for AnalyticsPeriod {
    fn default() -> Self {
        AnalyticsPeriod::Daily
    }
}

pub fn event_project_key(event: &AnalyticsEvent) -> String {
    if !event.project_id.trim().is_empty() {
        event.project_id.clone()
    } else if !event.project_path.trim().is_empty() {
        event.project_path.clone()
    } else if !event.project_name.trim().is_empty() {
        event.project_name.clone()
    } else {
        "".into()
    }
}

pub fn event_project_label(event: &AnalyticsEvent) -> String {
    let name = event.project_name.trim();
    if !name.is_empty() {
        return name.to_string();
    }
    if !event.project_path.trim().is_empty() {
        return event.project_path.clone();
    }
    if !event.project_id.trim().is_empty() {
        return event.project_id.clone();
    }
    "No project".into()
}

#[derive(Clone, Copy, Debug)]
struct LocalTime {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    weekday: i64,
}

#[cfg(unix)]
fn local_time(ms: u64) -> LocalTime {
    use std::mem::MaybeUninit;
    let secs = (ms / 1000) as libc::time_t;
    let mut tm = MaybeUninit::<libc::tm>::uninit();
    let ok = unsafe { !libc::localtime_r(&secs, tm.as_mut_ptr()).is_null() };
    if ok {
        let tm = unsafe { tm.assume_init() };
        LocalTime {
            year: tm.tm_year as i64 + 1900,
            month: tm.tm_mon as i64 + 1,
            day: tm.tm_mday as i64,
            hour: tm.tm_hour as i64,
            weekday: tm.tm_wday as i64,
        }
    } else {
        utc_time(ms)
    }
}

#[cfg(not(unix))]
fn local_time(ms: u64) -> LocalTime {
    utc_time(ms)
}

fn utc_time(ms: u64) -> LocalTime {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86400);
    let day_secs = secs.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    LocalTime {
        year,
        month,
        day,
        hour: day_secs / 3600,
        weekday: (days + 4).rem_euclid(7),
    }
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

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as i64;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as i64;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day)
}

