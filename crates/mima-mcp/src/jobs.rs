//! Background translation jobs started through MCP.
//!
//! Only one job runs at a time. The job translates with the project's saved
//! settings and glossary, writes `strings.jsonl` after every batch, and keeps
//! a snapshot readable through `translation_status`.

use crate::store;
use mima_core::model::{Origin, StringTable};
use mima_core::translate::{TranslateControl, TranslateItem, TranslateOptions};
use mima_core::{EngineId, GlossaryEntry, TranslationLock};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static CURRENT: LazyLock<Mutex<Option<Arc<Job>>>> = LazyLock::new(|| Mutex::new(None));
static JOB_SEQ: AtomicU64 = AtomicU64::new(1);

struct JobState {
    id: String,
    project_id: String,
    project_name: String,
    scope: String,
    status: &'static str,
    total: usize,
    processed: usize,
    translated: usize,
    failed: usize,
    denied: usize,
    started_unix: u64,
    finished_unix: Option<u64>,
    current_file: Option<String>,
    problems: BTreeMap<String, usize>,
    failed_keys: Vec<String>,
    message: Option<String>,
}

struct Job {
    state: Mutex<JobState>,
    control: Arc<TranslateControl>,
    started: Instant,
}

impl Job {
    fn snapshot(&self) -> Value {
        let st = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let elapsed = self.started.elapsed().as_secs();
        let remaining = st.total.saturating_sub(st.processed);
        let rate = if elapsed > 0 {
            ((st.translated as f64) * 60.0 / elapsed as f64 * 10.0).round() / 10.0
        } else {
            0.0
        };
        json!({
            "id": st.id,
            "project": { "id": st.project_id, "name": st.project_name },
            "scope": st.scope,
            "status": st.status,
            "total": st.total,
            "processed": st.processed,
            "translated": st.translated,
            "failed": st.failed,
            "denied": st.denied,
            "remaining": remaining,
            "elapsed_secs": elapsed,
            "strings_per_minute": rate,
            "started_unix": st.started_unix,
            "finished_unix": st.finished_unix,
            "current_file": st.current_file,
            "problems": st.problems,
            "failed_keys": st.failed_keys,
            "message": st.message,
        })
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn current_job() -> Option<Arc<Job>> {
    CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn is_active(job: &Job) -> bool {
    let st = job
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    matches!(st.status, "starting" | "running" | "cancelling")
}

/// Start a translation job. `indices` are global indices in `table`.
pub fn start(
    project: &store::ProjectEntry,
    table: &StringTable,
    cache_path: &Path,
    indices: Vec<usize>,
    scope: String,
    instruction: Option<String>,
) -> Result<Value, String> {
    if let Some(job) = current_job() {
        if is_active(&job) {
            let snapshot = job.snapshot();
            return Err(format!(
                "a translation job is already running ({}); poll translation_status or cancel it first",
                snapshot["id"].as_str().unwrap_or("?")
            ));
        }
    }

    let mut items = Vec::new();
    for index in indices {
        let Some(string) = table.strings.get(index) else {
            continue;
        };
        if string.source.trim().is_empty() {
            continue;
        }
        items.push(TranslateItem {
            id: index.to_string(),
            text: string.source.clone(),
            keep: string.keep.clone(),
            fix: string.problems.clone(),
        });
    }

    if items.is_empty() {
        return Ok(json!({
            "status": "nothing-to-do",
            "targets": 0,
            "message": "No matching strings need translation.",
        }));
    }

    let mut settings = store::translate_settings();
    if let Some(lang) = &project.source_lang {
        settings.source_lang = lang.clone();
    }
    if let Some(lang) = &project.target_lang {
        settings.target_lang = lang.clone();
    }
    let style = project
        .style
        .clone()
        .unwrap_or_else(|| settings.style.clone());
    let style_hint = mima_core::translate::style_instruction(&style);
    let user_hint = instruction.unwrap_or_default();
    let instruction = [style_hint, user_hint.as_str()]
        .into_iter()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let glossary: Vec<GlossaryEntry> = store::load_glossary(project)?.entries;
    let engine = store::engine_for(project);
    let prompt = store::load_prompt_template(engine);
    let lock = TranslationLock::acquire(cache_path).map_err(|e| e.to_string())?;

    let id = format!(
        "mcp-{}-{}",
        now_unix(),
        JOB_SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let total = items.len();
    let job = Arc::new(Job {
        state: Mutex::new(JobState {
            id: id.clone(),
            project_id: project.id.clone(),
            project_name: project.name.clone(),
            scope,
            status: "starting",
            total,
            processed: 0,
            translated: 0,
            failed: 0,
            denied: 0,
            started_unix: now_unix(),
            finished_unix: None,
            current_file: None,
            problems: BTreeMap::new(),
            failed_keys: Vec::new(),
            message: None,
        }),
        control: TranslateControl::new(),
        started: Instant::now(),
    });

    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(job.clone());
    }

    let thread_job = job.clone();
    let table = table.clone();
    let cache_path = cache_path.to_path_buf();
    let translate_plugins = project.translate_plugins;
    let project_id = project.id.clone();
    let project_name = project.name.clone();
    let project_path = project.path.clone();
    let spawned = std::thread::Builder::new()
        .name("mima-mcp-translate".into())
        .spawn(move || {
            run_job(
                thread_job,
                table,
                items,
                cache_path,
                settings,
                glossary,
                engine,
                prompt,
                instruction,
                lock,
                translate_plugins,
                project_id,
                project_name,
                project_path,
            );
        });

    if let Err(e) = spawned {
        if let Ok(mut current) = CURRENT.lock() {
            *current = None;
        }
        return Err(format!("could not start translation thread: {e}"));
    }

    Ok(json!({
        "job": job.snapshot(),
        "targets": total,
        "note": "Translation runs in the background. Keep Mima (or the mima-mcp process) running and poll translation_status; use translation_cancel to stop it.",
    }))
}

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
