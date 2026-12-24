#[allow(clippy::too_many_arguments)]
fn run_job(
    job: Arc<Job>,
    mut table: StringTable,
    items: Vec<TranslateItem>,
    cache_path: PathBuf,
    settings: store::TranslateSettings,
    glossary: Vec<GlossaryEntry>,
    engine: EngineId,
    prompt: Option<String>,
    instruction: String,
    _lock: TranslationLock,
    translate_plugins: bool,
    project_id: String,
    project_name: String,
    project_path: String,
) {
    if let Ok(mut st) = job.state.lock() {
        st.status = "running";
    }

    let opts = TranslateOptions {
        ai: &settings.ai,
        source_lang: &settings.source_lang,
        target_lang: &settings.target_lang,
        instruction: &instruction,
        glossary: &glossary,
        engine,
        prompt_override: prompt.as_deref(),
        think: settings.think,
        project_id: &project_id,
        project_name: &project_name,
        project_path: &project_path,
        operation: "translate",
    };

    let mut on_batch = |outcome: mima_core::BatchOutcome| {
        for result in &outcome.results {
            if let Ok(index) = result.id.parse::<usize>() {
                if let Some(string) = table.strings.get_mut(index) {
                    string.translation = Some(result.text.clone());
                    string.origin = Origin::Machine;
                    string.problems = result.problems.clone();
                }
            }
        }
        for id in &outcome.failed_ids {
            if let Ok(index) = id.parse::<usize>() {
                if let Some(string) = table.strings.get_mut(index) {
                    if string
                        .translation
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                    {
                        string.problems = vec!["no answer".into()];
                    }
                }
            }
        }
        for denied in &outcome.denied {
            if let Ok(index) = denied.id.parse::<usize>() {
                if let Some(string) = table.strings.get_mut(index) {
                    string.problems = vec![format!("provider denied: {}", denied.reason)];
                }
            }
        }

        let _ = mima_core::save_cache(&cache_path, &table, translate_plugins);

        if let Ok(mut st) = job.state.lock() {
            st.processed += outcome.sent;
            st.translated += outcome.results.len();
            st.failed += outcome.failed_ids.len();
            st.denied += outcome.denied.len();
            for result in &outcome.results {
                for problem in &result.problems {
                    *st.problems.entry(problem.clone()).or_insert(0) += 1;
                }
            }
            if !outcome.denied.is_empty() {
                *st.problems.entry("provider denied".into()).or_insert(0) +=
                    outcome.denied.len();
            }
            if st.failed_keys.len() < 50 {
                for id in &outcome.failed_ids {
                    if let Ok(index) = id.parse::<usize>() {
                        if let Some(string) = table.strings.get(index) {
                            st.failed_keys.push(string.key.clone());
                        }
                    }
                }
            }
            if let Some(first) = outcome.results.first() {
                if let Ok(index) = first.id.parse::<usize>() {
                    if let Some(string) = table.strings.get(index) {
                        st.current_file = Some(store::file_of(&string.key).to_string());
                    }
                }
            }
        }
    };

    let result = mima_core::translate_batch(
        &opts,
        &items,
        settings.batch_size,
        &job.control,
        &mut on_batch,
    );

    let cancelled = job.control.is_cancelled();
    if let Ok(mut st) = job.state.lock() {
        st.finished_unix = Some(now_unix());
        if cancelled {
            st.status = "cancelled";
            st.message = Some("Translation cancelled.".into());
        } else if let Err(e) = result {
            st.status = "error";
            st.message = Some(e.to_string());
        } else {
            st.status = "done";
            let denied = if st.denied > 0 {
                format!(", {} denied by provider", st.denied)
            } else {
                String::new()
            };
            st.message = Some(format!(
                "Translated {} of {} strings ({} failed{}).",
                st.translated, st.total, st.failed, denied
            ));
        }
    }
}

/// Return the current (or last) job. With `job_id`, require a matching id.
pub fn status(job_id: Option<&str>) -> Result<Value, String> {
    let Some(job) = current_job() else {
        return Ok(json!({
            "status": "idle",
            "message": "No translation job has run since the MCP server started.",
        }));
    };
    if let Some(wanted) = job_id {
        let current = job
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .id
            .clone();
        if wanted != current {
            return Err(format!(
                "job `{wanted}` is not the current job; current job is `{current}`"
            ));
        }
    }
    Ok(job.snapshot())
}

/// Cancel the current (or last) job. Finished jobs are returned unchanged.
pub fn cancel(job_id: Option<&str>) -> Result<Value, String> {
    let Some(job) = current_job() else {
        return Err("no translation job is running".into());
    };
    if let Some(wanted) = job_id {
        let current = job
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .id
            .clone();
        if wanted != current {
            return Err(format!(
                "job `{wanted}` is not the current job; current job is `{current}`"
            ));
        }
    }

    if is_active(&job) {
        job.control.cancel();
        if let Ok(mut st) = job.state.lock() {
            st.status = "cancelling";
            st.message = Some("Cancelling after the current batch…".into());
        }
    }
    Ok(job.snapshot())
}
