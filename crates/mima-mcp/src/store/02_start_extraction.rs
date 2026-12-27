/// Extract strings for a registered project on a background thread. Safe to
/// call repeatedly; a second call joins the in-flight extraction.
pub fn start_extraction(root: PathBuf, entry: ProjectEntry) -> Result<(), String> {
    let path = entry.path.clone();
    if is_extracting(&path) {
        return Ok(());
    }
    if let Ok(mut list) = EXTRACTING.lock() {
        if list.iter().any(|p| p == &path) {
            return Ok(());
        }
        list.push(path.clone());
    }
    if let Ok(mut errors) = EXTRACT_ERRORS.lock() {
        errors.retain(|(p, _)| p != &path);
    }
    let spawn = std::thread::Builder::new()
        .name("mima-mcp-extract".into())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                let cache = prepare_cache_path(&entry)
                    .ok_or_else(|| "cannot determine the project cache path".to_string())?;
                let previous = mima_core::load_cache(&cache).ok();
                let engine = mima_core::detect_engine(&root);
                let mut table = match engine {
                    mima_core::EngineId::Kirikiri => mima_core::extract_kirikiri(&root)
                        .map_err(|e| format!("extraction failed: {e}"))?,
                    mima_core::EngineId::RenPy => mima_core::extract_renpy(&root)
                        .map_err(|e| format!("extraction failed: {e}"))?,
                    mima_core::EngineId::TyranoScript => mima_core::extract_tyrano(&root)
                        .map_err(|e| format!("extraction failed: {e}"))?,
                    mima_core::EngineId::LiveMaker => mima_core::extract_livemaker(&root)
                        .map_err(|e| format!("extraction failed: {e}"))?,
                    mima_core::EngineId::Artemis => mima_core::extract_artemis(&root)
                        .map_err(|e| format!("extraction failed: {e}"))?,
                    mima_core::EngineId::Unsupported => {
                        return Err(format!(
                            "no supported game found under {} (RPG Maker data/System.json, KiriKiri *.xp3, Ren'Py game/ scripts, TyranoScript app.asar / data/scenario/*.ks, LiveMaker game.dat VFF, or Artemis PF8 *.pfs)",
                            root.display()
                        ));
                    }
                    _ => mima_core::extract_rpgm_opts(
                        &root,
                        mima_core::ExtractOptions {
                            translate_plugins: entry.translate_plugins,
                            backup_dir: backup_dir_for(&entry),
                        },
                    )
                    .map_err(|e| format!("extraction failed: {e}"))?,
                };
                if let Some(prev) = previous {
                    mima_core::merge_previous(&mut table, &prev);
                }
                mima_core::cleanup_table(&mut table);
                mima_core::save_cache(&cache, &table, entry.translate_plugins)
                    .map_err(|e| format!("cannot write cache {}: {e}", cache.display()))?;
                let translated = table
                    .strings
                    .iter()
                    .filter(|s| !s.translation.as_deref().unwrap_or("").trim().is_empty())
                    .count();
                update_project_counts(
                    &entry.path,
                    table.strings.len(),
                    translated,
                    table.encryption.clone(),
                )
            })();
            if let Err(e) = result {
                eprintln!(
                    "[mima-mcp] extraction failed for {}: {e}",
                    entry.path
                );
                if let Ok(mut errors) = EXTRACT_ERRORS.lock() {
                    errors.retain(|(p, _)| p != &entry.path);
                    errors.push((entry.path.clone(), e));
                }
            }
            if let Ok(mut list) = EXTRACTING.lock() {
                list.retain(|p| p != &entry.path);
            }
        });
    if let Err(e) = spawn {
        if let Ok(mut list) = EXTRACTING.lock() {
            list.retain(|p| p != &path);
        }
        return Err(format!("could not start extraction thread: {e}"));
    }
    Ok(())
}

/// Last extraction error for a project path, if the most recent run failed.
pub fn extraction_error(path: &str) -> Option<String> {
    EXTRACT_ERRORS.lock().ok().and_then(|errors| {
        errors
            .iter()
            .find(|(p, _)| p == path || same_path(p, path))
            .map(|(_, e)| e.clone())
    })
}

/// Wait up to `timeout` for the project's extraction to finish.
pub fn wait_extraction(path: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if !is_extracting(path) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !is_extracting(path)
}

fn same_path(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (
        std::fs::canonicalize(a).ok(),
        std::fs::canonicalize(b).ok(),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn candidates(list: &[ProjectEntry]) -> String {
    if list.is_empty() {
        return "none".into();
    }
    list.iter()
        .take(15)
        .map(|p| {
            let id = if p.id.is_empty() { "?" } else { p.id.as_str() };
            format!("\"{}\" (id {id}) — {}", p.name, p.path)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Resolve a project by id, exact name, exact path, or unique substring.
/// With no query, a single known project is selected automatically.
pub fn resolve_project(query: Option<&str>) -> Result<ProjectEntry, String> {
    let list = projects()?;
    let Some(raw) = query.map(str::trim).filter(|q| !q.is_empty()) else {
        return match list.as_slice() {
            [] => Err("No Mima projects found. Create one with the create_project tool \
                 or in the Mima app (~/.config/Mima/projects.json is missing or empty)."
                .into()),
            [one] => Ok(one.clone()),
            _ => Err(format!(
                "Several projects are known; pass `project` as an id, name, \
                 path, or unique substring. Candidates: {}",
                candidates(&list)
            )),
        };
    };

    if let Some(p) = list.iter().find(|p| p.id == raw) {
        return Ok(p.clone());
    }
    if let Some(p) = list.iter().find(|p| p.path == raw) {
        return Ok(p.clone());
    }
    if let Some(p) = list.iter().find(|p| p.name.eq_ignore_ascii_case(raw)) {
        return Ok(p.clone());
    }

    let needle = raw.to_lowercase();
    let hits: Vec<&ProjectEntry> = list
        .iter()
        .filter(|p| {
            p.id.to_lowercase().contains(&needle)
                || p.name.to_lowercase().contains(&needle)
                || p.path.to_lowercase().contains(&needle)
        })
        .collect();

    match hits.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "No project matches `{raw}`. Known projects: {}",
            candidates(&list)
        )),
        _ => {
            let owned: Vec<ProjectEntry> = hits.iter().map(|p| (*p).clone()).collect();
            Err(format!(
                "`{raw}` matches several projects; use a full id or path. \
                 Candidates: {}",
                candidates(&owned)
            ))
        }
    }
}

// ─── Strings cache ───────────────────────────────────────────────────────

pub struct LoadedTable {
    pub table: Arc<StringTable>,
    pub cache_path: PathBuf,
    pub modified: Option<SystemTime>,
    pub bytes: u64,
}

struct Cached {
    modified: Option<SystemTime>,
    bytes: u64,
    table: Arc<StringTable>,
}

static TABLES: LazyLock<Mutex<HashMap<PathBuf, Cached>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn load_table(project: &ProjectEntry) -> Result<LoadedTable, String> {
    let candidates = cache_candidates(project);
    let preferred = prepare_cache_path(project);
    let mut cache_path = preferred.clone().filter(|path| path.is_file());

    // Last resort: the old hash-named per-game cache. Copy it to the active
    // location so later writes use one place.
    if cache_path.is_none() {
        if let Some(legacy) = legacy_cache_path(&project.path).filter(|path| path.is_file()) {
            if let Some(dest) = &preferred {
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::copy(&legacy, dest).is_ok() {
                    cache_path = Some(dest.clone());
                }
            } else {
                cache_path = Some(legacy);
            }
        }
    }

    let cache_path = cache_path.ok_or_else(|| {
        format!(
            "No extracted strings cache found for project \"{}\" (id {}). \
             Open the project in Mima once so extraction finishes. Looked for: {}",
            project.name,
            if project.id.is_empty() {
                "?"
            } else {
                &project.id
            },
            candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;

    let meta = std::fs::metadata(&cache_path)
        .map_err(|e| format!("cannot stat {}: {e}", cache_path.display()))?;
    let modified = meta.modified().ok();
    let bytes = meta.len();

    if let Ok(cache) = TABLES.lock() {
        if let Some(c) = cache.get(&cache_path) {
            if c.bytes == bytes && c.modified == modified {
                return Ok(LoadedTable {
                    table: c.table.clone(),
                    cache_path,
                    modified,
                    bytes,
                });
            }
        }
    }

    let table = mima_core::load_cache(&cache_path)
        .map_err(|e| format!("failed to read {}: {e}", cache_path.display()))?;
    let table = Arc::new(table);

    if let Ok(mut cache) = TABLES.lock() {
        cache.insert(
            cache_path.clone(),
            Cached {
                modified,
                bytes,
                table: table.clone(),
            },
        );
    }

    Ok(LoadedTable {
        table,
        cache_path,
        modified,
        bytes,
    })
}

pub fn modified_unix(modified: Option<SystemTime>) -> Option<u64> {
    modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

// ─── Settings ────────────────────────────────────────────────────────────

/// The app's translation settings, reduced to the fields useful as context.
pub fn settings_summary() -> Value {
    let Some(path) = config_dir().map(|dir| dir.join("settings.json")) else {
        return json!({});
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return json!({});
    };
    let Ok(settings) = serde_json::from_str::<Value>(&text) else {
        return json!({});
    };
    let provider = settings
        .get("provider")
        .and_then(Value::as_str)
        .map(AiProvider::parse)
        .unwrap_or_default();
    let active_model = match provider {
        AiProvider::OpenCode => settings.get("opencode_model").cloned(),
        AiProvider::Claude => settings.get("claude_model").cloned(),
        AiProvider::Ollama => settings.get("model").cloned(),
    }
    .unwrap_or(Value::Null);
    json!({
        "provider": provider.id(),
        "provider_label": provider.label(),
        "source_language": settings.get("source_lang").cloned().unwrap_or(Value::Null),
        "target_language": settings.get("target_lang").cloned().unwrap_or(Value::Null),
        "model": active_model,
        "opencode_url": settings.get("opencode_url").cloned().unwrap_or(Value::Null),
        "claude_url": settings.get("claude_url").cloned().unwrap_or(Value::Null),
        "think": settings.get("think").cloned().unwrap_or(Value::Null),
        "batch_size": settings.get("batch_size").cloned().unwrap_or(Value::Null),
        "cache_location": cache_location().as_str(),
        "style": settings.get("style").cloned().unwrap_or(Value::Null),
        "analytics_enabled": settings
            .get("analytics_enabled")
            .cloned()
            .unwrap_or(Value::Bool(true)),
    })
}

/// Concrete translation settings for a background MCP job.
#[derive(Debug, Clone)]
pub struct TranslateSettings {
    pub ai: ProviderConfig,
    pub source_lang: String,
    pub target_lang: String,
    pub think: bool,
    pub batch_size: usize,
    pub style: String,
}

