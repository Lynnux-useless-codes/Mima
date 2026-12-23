//! Local-only usage analytics.
//!
//! Events are appended to `~/.config/Mima/analytics.jsonl` and never leave
//! the computer. Recording can be disabled from Settings → Storage; existing
//! history remains readable locally.

use crate::provider::UsageTokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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

fn month_short(month: i64) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "?",
    }
}

fn monday_of_local_date(lt: LocalTime) -> i64 {
    let days = days_from_civil(lt.year, lt.month, lt.day);
    let offset = (lt.weekday + 6).rem_euclid(7); // Monday = 0 ... Sunday = 6
    days - offset
}

fn bucket_key_for_ts(ts: u64, period: AnalyticsPeriod) -> String {
    let lt = local_time(ts);
    match period {
        AnalyticsPeriod::Hourly => {
            format!("{:04}{:02}{:02}{:02}", lt.year, lt.month, lt.day, lt.hour)
        }
        AnalyticsPeriod::Daily => format!("{:04}{:02}{:02}", lt.year, lt.month, lt.day),
        AnalyticsPeriod::Weekly => {
            let (y, m, d) = civil_from_days(monday_of_local_date(lt));
            format!("{y:04}{m:02}{d:02}")
        }
        AnalyticsPeriod::Monthly => format!("{:04}{:02}", lt.year, lt.month),
        AnalyticsPeriod::Yearly => format!("{:04}", lt.year),
        AnalyticsPeriod::AllTime => "all".into(),
    }
}

fn make_buckets(
    period: AnalyticsPeriod,
    events: &[&AnalyticsEvent],
    now_ms: u64,
) -> Vec<AnalyticsBucket> {
    let now = local_time(now_ms);
    let today_days = days_from_civil(now.year, now.month, now.day);
    let mut buckets = Vec::new();
    match period {
        AnalyticsPeriod::Hourly => {
            for i in (0..24i64).rev() {
                let ts = now_ms.saturating_sub((i as u64).saturating_mul(3_600_000));
                let lt = local_time(ts);
                buckets.push((
                    format!(
                        "{:04}{:02}{:02}{:02}",
                        lt.year, lt.month, lt.day, lt.hour
                    ),
                    format!(
                        "{} {} {:02}:00",
                        month_short(lt.month),
                        lt.day,
                        lt.hour
                    ),
                ));
            }
        }
        AnalyticsPeriod::Daily => {
            for i in (0..30i64).rev() {
                let (y, m, d) = civil_from_days(today_days - i);
                buckets.push((
                    format!("{y:04}{m:02}{d:02}"),
                    format!("{} {}", month_short(m), d),
                ));
            }
        }
        AnalyticsPeriod::Weekly => {
            let monday = monday_of_local_date(now);
            for i in (0..12i64).rev() {
                let (y, m, d) = civil_from_days(monday - i * 7);
                buckets.push((
                    format!("{y:04}{m:02}{d:02}"),
                    format!("Wk {} {}", month_short(m), d),
                ));
            }
        }
        AnalyticsPeriod::Monthly => {
            let current = now.year * 12 + (now.month - 1);
            for i in (0..12i64).rev() {
                let total = current - i;
                let y = total.div_euclid(12);
                let m = total.rem_euclid(12) + 1;
                buckets.push((
                    format!("{y:04}{m:02}"),
                    format!("{} {}", month_short(m), y),
                ));
            }
        }
        AnalyticsPeriod::Yearly => {
            let mut years: BTreeSet<i64> = BTreeSet::new();
            years.insert(now.year);
            for event in events {
                years.insert(local_time(event.ts).year);
            }
            for year in years {
                buckets.push((format!("{year:04}"), format!("{year}")));
            }
        }
        AnalyticsPeriod::AllTime => {
            buckets.push(("all".into(), "All time".into()));
        }
    }
    buckets
        .into_iter()
        .map(|(key, label)| AnalyticsBucket {
            key,
            label,
            totals: AnalyticsTotals::default(),
        })
        .collect()
}

fn match_project(event: &AnalyticsEvent, project_filter: Option<&str>) -> bool {
    match project_filter {
        None => true,
        Some(filter) => event_project_key(event) == filter,
    }
}

/// Build the full report for a period and optional project filter.
pub fn build_report(
    events: &[AnalyticsEvent],
    period: AnalyticsPeriod,
    project_filter: Option<&str>,
    now_ms: u64,
) -> AnalyticsReport {
    let filtered: Vec<&AnalyticsEvent> = events
        .iter()
        .filter(|event| match_project(event, project_filter))
        .collect();
    let mut buckets = make_buckets(period, &filtered, now_ms);
    let index_by_key: HashMap<String, usize> = buckets
        .iter()
        .enumerate()
        .map(|(i, bucket)| (bucket.key.clone(), i))
        .collect();
    let mut totals = AnalyticsTotals::default();
    let mut models: BTreeMap<(String, String), ProviderModelAnalytics> = BTreeMap::new();
    let mut operations: BTreeMap<String, OperationAnalytics> = BTreeMap::new();

    for event in &filtered {
        let key = bucket_key_for_ts(event.ts, period);
        let Some(&bucket_index) = index_by_key.get(&key) else {
            continue;
        };
        buckets[bucket_index].totals.add_event(event);
        totals.add_event(event);

        let provider = if event.provider.trim().is_empty() {
            "unknown".to_string()
        } else {
            event.provider.clone()
        };
        let model = if event.model.trim().is_empty() {
            "unknown".to_string()
        } else {
            event.model.clone()
        };
        let model_entry = models
            .entry((provider.clone(), model.clone()))
            .or_insert_with(|| ProviderModelAnalytics {
                provider,
                model,
                ..Default::default()
            });
        model_entry.totals.add_event(event);
        model_entry.last_ts = model_entry.last_ts.max(event.ts);

        let operation = if event.operation.trim().is_empty() {
            "other".to_string()
        } else {
            event.operation.clone()
        };
        operations
            .entry(operation.clone())
            .or_insert_with(|| OperationAnalytics {
                operation,
                ..Default::default()
            })
            .totals
            .add_event(event);
    }

    let mut models: Vec<ProviderModelAnalytics> = models.into_values().collect();
    models.sort_by(|a, b| {
        b.totals
            .total_tokens()
            .cmp(&a.totals.total_tokens())
            .then(b.totals.strings.cmp(&a.totals.strings))
            .then(b.totals.events.cmp(&a.totals.events))
            .then(a.provider.cmp(&b.provider))
            .then(a.model.cmp(&b.model))
    });

    let mut operations: Vec<OperationAnalytics> = operations.into_values().collect();
    operations.sort_by(|a, b| {
        b.totals
            .events
            .cmp(&a.totals.events)
            .then(a.operation.cmp(&b.operation))
    });

    AnalyticsReport {
        period,
        project_filter: project_filter.map(str::to_string),
        buckets,
        totals,
        models,
        operations,
    }
}

/// Project breakdown for the selected period. This intentionally ignores the
/// active project filter so the project table/chips can still switch projects.
pub fn project_analytics(
    events: &[AnalyticsEvent],
    period: AnalyticsPeriod,
    now_ms: u64,
) -> Vec<ProjectAnalytics> {
    let all_refs: Vec<&AnalyticsEvent> = events.iter().collect();
    let buckets = make_buckets(period, &all_refs, now_ms);
    let keys: std::collections::HashSet<String> =
        buckets.into_iter().map(|bucket| bucket.key).collect();
    let mut projects: HashMap<String, ProjectAnalytics> = HashMap::new();
    for event in events {
        if !keys.contains(&bucket_key_for_ts(event.ts, period)) {
            continue;
        }
        let key = event_project_key(event);
        let entry = projects
            .entry(key.clone())
            .or_insert_with(|| ProjectAnalytics {
                project_id: key,
                project_name: event_project_label(event),
                project_path: event.project_path.clone(),
                ..Default::default()
            });
        if !event.project_name.trim().is_empty() {
            entry.project_name = event.project_name.clone();
        }
        if !event.project_path.trim().is_empty() {
            entry.project_path = event.project_path.clone();
        }
        entry.totals.add_event(event);
        entry.last_ts = entry.last_ts.max(event.ts);
    }
    let mut projects: Vec<ProjectAnalytics> = projects.into_values().collect();
    projects.sort_by(|a, b| {
        b.last_ts
            .cmp(&a.last_ts)
            .then(b.totals.total_tokens().cmp(&a.totals.total_tokens()))
            .then(b.totals.strings.cmp(&a.totals.strings))
            .then(a.project_name.cmp(&b.project_name))
    });
    projects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(ts: u64, project: &str, strings: u64, images: u64, input: u64, output: u64) -> AnalyticsEvent {
        AnalyticsEvent {
            ts,
            operation: "translate".into(),
            strings,
            images,
            tokens: UsageTokens {
                input,
                output,
                ..Default::default()
            },
            project_id: project.into(),
            project_name: format!("Project {project}"),
            provider: "ollama".into(),
            model: "gemma4:12b".into(),
            ..Default::default()
        }
    }

    #[test]
    fn aggregates_buckets_projects_models_and_filters() {
        let now = 1_800_000_000_000u64;
        let events = vec![
            event(now - 1_000, "a", 5, 0, 100, 20),
            event(now - 2 * 86_400_000, "a", 3, 1, 50, 10),
            event(now - 40 * 86_400_000, "b", 9, 2, 200, 40),
        ];
        let report = build_report(&events, AnalyticsPeriod::Daily, Some("a"), now);
        assert_eq!(report.totals.strings, 8);
        assert_eq!(report.totals.images, 1);
        assert_eq!(report.totals.input_tokens(), 150);
        assert_eq!(report.totals.output_tokens(), 30);
        assert_eq!(report.buckets.len(), 30);
        assert_eq!(report.models.len(), 1);
        assert_eq!(report.models[0].model, "gemma4:12b");

        let all = build_report(&events, AnalyticsPeriod::AllTime, None, now);
        assert_eq!(all.totals.strings, 17);
        assert_eq!(all.totals.images, 3);
        assert_eq!(all.totals.total_tokens(), 420);

        let projects = project_analytics(&events, AnalyticsPeriod::AllTime, now);
        assert_eq!(projects.len(), 2);
        let a = projects.iter().find(|p| p.project_id == "a").unwrap();
        assert_eq!(a.totals.strings, 8);
        let b = projects.iter().find(|p| p.project_id == "b").unwrap();
        assert_eq!(b.totals.strings, 9);

        let hourly = build_report(&events, AnalyticsPeriod::Hourly, None, now);
        assert_eq!(hourly.totals.strings, 5);
        assert_eq!(hourly.buckets.len(), 24);
    }

    #[test]
    fn tracks_estimated_flag_and_operations() {
        let now = 1_800_000_000_000u64;
        let mut e = event(now, "p", 2, 0, 10, 5);
        e.tokens_estimated = true;
        e.operation = "image_text".into();
        let report = build_report(&[e], AnalyticsPeriod::AllTime, None, now);
        assert!(report.totals.tokens_estimated);
        assert_eq!(report.operations.len(), 1);
        assert_eq!(report.operations[0].operation, "image_text");
    }
}
