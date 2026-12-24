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

