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
