//! Read-only access to the state the Mima desktop app keeps on disk.
//!
//! Nothing in here writes to the config directory. Caches are keyed by the
//! strings file's size + mtime so repeated MCP calls are cheap while still
//! picking up edits the UI saves.

use mima_core::model::{GameString, Origin, StringTable};
use mima_core::provider::{AiProvider, ProviderConfig};
use mima_core::EngineId;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Projects with an extraction thread currently running (by game path).
static EXTRACTING: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// Last extraction error per game path.
static EXTRACT_ERRORS: LazyLock<Mutex<Vec<(String, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 500;

/// One project entry from `projects.json` (same shape the UI writes).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProjectEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub engine: String,
    /// Detected archive protection (e.g. `Protected XP3`), if any.
    #[serde(default)]
    pub encryption: Option<String>,
    #[serde(default)]
    pub strings: usize,
    #[serde(default)]
    pub translated: usize,
    #[serde(default)]
    pub source_lang: Option<String>,
    #[serde(default)]
    pub target_lang: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    /// Also translate hardcoded strings in `js/plugins/*.js`.
    #[serde(default)]
    pub translate_plugins: bool,
}

// ─── Paths ───────────────────────────────────────────────────────────────

pub fn config_dir() -> Option<PathBuf> {
    mima_core::config_dir()
}

pub fn projects_file() -> Option<PathBuf> {
    Some(config_dir()?.join("projects.json"))
}

/// Where per-project caches live, matching the desktop app's setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CacheLocation {
    #[default]
    Config,
    Project,
}

impl CacheLocation {
    fn other(self) -> Self {
        match self {
            CacheLocation::Config => CacheLocation::Project,
            CacheLocation::Project => CacheLocation::Config,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CacheLocation::Config => "config",
            CacheLocation::Project => "project",
        }
    }
}

pub fn cache_location() -> CacheLocation {
    let Some(path) = config_dir().map(|dir| dir.join("settings.json")) else {
        return CacheLocation::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return CacheLocation::default();
    };
    let Ok(settings) = serde_json::from_str::<Value>(&text) else {
        return CacheLocation::default();
    };
    if settings
        .get("cache_location")
        .and_then(Value::as_str)
        .map(|value| value.eq_ignore_ascii_case("project"))
        .unwrap_or(false)
    {
        CacheLocation::Project
    } else {
        CacheLocation::Config
    }
}

fn cache_dir_for(project: &ProjectEntry, location: CacheLocation) -> Option<PathBuf> {
    match location {
        CacheLocation::Project => {
            if project.path.is_empty() {
                None
            } else {
                Some(PathBuf::from(&project.path).join(".mima"))
            }
        }
        CacheLocation::Config => {
            if project.id.is_empty() {
                None
            } else {
                Some(
                    config_dir()?
                        .join("cache")
                        .join("projects")
                        .join(&project.id),
                )
            }
        }
    }
}

fn cache_path_for(project: &ProjectEntry, location: CacheLocation) -> Option<PathBuf> {
    Some(cache_dir_for(project, location)?.join("strings.jsonl"))
}

fn glossary_path_for(project: &ProjectEntry, location: CacheLocation) -> Option<PathBuf> {
    Some(cache_dir_for(project, location)?.join("glossary.json"))
}

/// Preferred cache path, lazily copying a cache from the other location.
pub fn prepare_cache_path(project: &ProjectEntry) -> Option<PathBuf> {
    let location = cache_location();
    let preferred = cache_path_for(project, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = cache_path_for(project, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

fn prepare_glossary_path(project: &ProjectEntry) -> Option<PathBuf> {
    let location = cache_location();
    let preferred = glossary_path_for(project, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = glossary_path_for(project, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

/// Older builds kept one cache per game root, before projects got ids.
fn legacy_cache_path(path: &str) -> Option<PathBuf> {
    Some(
        config_dir()?
            .join("cache")
            .join(mima_core::cache_key(Path::new(path))),
    )
}

pub fn cache_exists(project: &ProjectEntry) -> bool {
    cache_candidates(project).iter().any(|p| p.is_file())
}

fn cache_candidates(project: &ProjectEntry) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let location = cache_location();
    for location in [location, location.other()] {
        if let Some(p) = cache_path_for(project, location) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    if let Some(p) = legacy_cache_path(&project.path) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

// ─── Projects ────────────────────────────────────────────────────────────

pub fn projects() -> Result<Vec<ProjectEntry>, String> {
    let file = projects_file()
        .ok_or_else(|| "HOME is not set; cannot locate ~/.config/Mima".to_string())?;
    match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("invalid project index {}: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("cannot read {}: {e}", file.display())),
    }
}

/// CUID-like project id: millisecond prefix + 64 random bits.
pub fn new_project_id() -> String {
    use std::io::Read as _;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut bytes = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    }
    let random: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("m{millis:x}{random}")
}

/// Resolve a user-supplied folder to the RPG Maker root (game / www / Game).
pub fn resolve_game_root(path: &Path) -> PathBuf {
    if path.join("game").is_dir() {
        return path.to_path_buf();
    }
    if path.file_name().map(|n| n == "game").unwrap_or(false) {
        if let Some(parent) = path.parent() {
            if parent.join("renpy").is_dir() || parent.join("lib").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    let candidates = [
        path.to_path_buf(),
        path.join("Game"),
        path.join("www"),
        path.join("www").join("Game"),
    ];
    for candidate in candidates {
        if candidate.join("data").join("System.json").is_file() {
            return candidate;
        }
    }
    path.to_path_buf()
}

/// Add or update one project in `projects.json`. Existing entries are
/// matched by resolved path and keep their id and counts.
pub fn save_project(entry: &ProjectEntry) -> Result<(), String> {
    let file = projects_file()
        .ok_or_else(|| "HOME is not set; cannot locate ~/.config/Mima".to_string())?;
    let mut list = projects()?;
    match list
        .iter_mut()
        .find(|p| p.path == entry.path || same_path(&p.path, &entry.path))
    {
        Some(existing) => *existing = entry.clone(),
        None => list.push(entry.clone()),
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&list)
        .map_err(|e| format!("cannot serialize projects: {e}"))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("cannot replace {}: {e}", file.display()))?;
    Ok(())
}

/// Update only the counts and detected encryption of a project (used by the
/// extraction worker).
pub fn update_project_counts(
    path: &str,
    strings: usize,
    translated: usize,
    encryption: Option<String>,
) -> Result<(), String> {
    let Some(file) = projects_file() else {
        return Err("HOME is not set; cannot locate ~/.config/Mima".into());
    };
    let mut list = projects()?;
    let Some(entry) = list.iter_mut().find(|p| p.path == path || same_path(&p.path, path)) else {
        return Ok(());
    };
    entry.strings = strings;
    entry.translated = translated;
    entry.encryption = encryption;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&list)
        .map_err(|e| format!("cannot serialize projects: {e}"))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &file)
        .map_err(|e| format!("cannot replace {}: {e}", file.display()))?;
    Ok(())
}

pub fn is_extracting(path: &str) -> bool {
    EXTRACTING
        .lock()
        .map(|list| list.iter().any(|p| p == path || same_path(p, path)))
        .unwrap_or(false)
}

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
                    mima_core::EngineId::Unsupported => {
                        return Err(format!(
                            "no supported game found under {} (RPG Maker data/System.json, KiriKiri *.xp3, or Ren'Py game/ scripts)",
                            root.display()
                        ));
                    }
                    _ => mima_core::extract_rpgm_opts(
                        &root,
                        mima_core::ExtractOptions {
                            translate_plugins: entry.translate_plugins,
                        },
                    )
                    .map_err(|e| format!("extraction failed: {e}"))?,
                };
                if let Some(prev) = previous {
                    mima_core::merge_previous(&mut table, &prev);
                }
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

pub fn translate_settings() -> TranslateSettings {
    let mut settings = TranslateSettings {
        ai: ProviderConfig::ollama("http://127.0.0.1:11434", "gemma4:12b"),
        source_lang: "Japanese".into(),
        target_lang: "English".into(),
        think: false,
        batch_size: 15,
        style: "default".into(),
    };

    let Some(path) = config_dir().map(|dir| dir.join("settings.json")) else {
        return settings;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return settings;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return settings;
    };

    let provider = value
        .get("provider")
        .and_then(Value::as_str)
        .map(AiProvider::parse)
        .unwrap_or_default();
    match provider {
        AiProvider::Ollama => {
            let mut host = value
                .get("ollama_host")
                .and_then(Value::as_str)
                .unwrap_or("http://127.0.0.1")
                .to_string();
            let mut port = value
                .get("ollama_port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(11434);
            // Legacy settings sometimes stored the port inside the host string.
            if let Some(idx) = host.rfind(':') {
                if let Ok(embedded) = host[idx + 1..].parse::<u16>() {
                    port = embedded;
                    host.truncate(idx);
                }
            }
            let mut model = "gemma4:12b".to_string();
            if let Some(value) = value.get("model").and_then(Value::as_str) {
                if !value.trim().is_empty() {
                    model = value.to_string();
                }
            }
            settings.ai = ProviderConfig::ollama(format!("{host}:{port}"), model);
        }
        AiProvider::OpenCode => {
            let endpoint = value
                .get("opencode_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let password = value
                .get("opencode_password")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let model = value
                .get("opencode_model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            settings.ai = ProviderConfig::opencode(endpoint, password, model);
        }
        AiProvider::Claude => {
            let endpoint = value
                .get("claude_url")
                .and_then(Value::as_str)
                .unwrap_or("https://api.anthropic.com")
                .to_string();
            let api_key = value
                .get("claude_api_key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let model = value
                .get("claude_model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            settings.ai = ProviderConfig::claude(endpoint, api_key, model);
        }
    }
    if let Some(lang) = value.get("source_lang").and_then(Value::as_str) {
        settings.source_lang = lang.to_string();
    }
    if let Some(lang) = value.get("target_lang").and_then(Value::as_str) {
        settings.target_lang = lang.to_string();
    }
    if let Some(think) = value.get("think").and_then(Value::as_bool) {
        settings.think = think;
    }
    if let Some(batch) = value.get("batch_size").and_then(Value::as_u64) {
        settings.batch_size = usize::try_from(batch).unwrap_or(15).max(1);
    }
    if let Some(style) = value.get("style").and_then(Value::as_str) {
        if !style.trim().is_empty() {
            settings.style = style.to_string();
        }
    }
    settings
}

pub fn engine_for(project: &ProjectEntry) -> EngineId {
    let engine = project.engine.to_lowercase();
    if engine.contains("kirikiri") {
        EngineId::Kirikiri
    } else if engine.contains("ren'py") || engine.contains("renpy") {
        EngineId::RenPy
    } else if engine.contains("mz") {
        EngineId::RpgMakerMz
    } else if engine.contains("mv") {
        EngineId::RpgMakerMv
    } else {
        EngineId::Unsupported
    }
}

/// Effective translation settings for this project plus its raw overrides.
pub fn project_translation(project: &ProjectEntry) -> Value {
    let settings = translate_settings();
    let source = project
        .source_lang
        .clone()
        .unwrap_or(settings.source_lang);
    let target = project
        .target_lang
        .clone()
        .unwrap_or(settings.target_lang);
    let style = project.style.clone().unwrap_or(settings.style);
    json!({
        "source_language": source,
        "target_language": target,
        "style": style,
        "translate_plugins": project.translate_plugins,
        "overrides": {
            "source_language": project.source_lang,
            "target_language": project.target_lang,
            "style": project.style,
            "translate_plugins": project.translate_plugins,
        }
    })
}

pub fn load_prompt_template(engine: EngineId) -> Option<String> {
    let name = match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => "rpgmaker.txt",
        EngineId::Kirikiri => "kirikiri.txt",
        EngineId::RenPy => "renpy.txt",
        EngineId::Unsupported => "generic.txt",
    };
    config_dir()
        .map(|dir| dir.join("prompts").join(name))
        .filter(|path| path.is_file())
        .and_then(|path| std::fs::read_to_string(path).ok())
}

// ─── Statistics ──────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, Serialize)]
pub struct ByOrigin {
    pub none: usize,
    pub machine: usize,
    pub edited: usize,
    pub adopted: usize,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub strings: usize,
    pub translated: usize,
    pub untranslated: usize,
    pub percent: f64,
    pub source_chars: usize,
    pub translation_chars: usize,
    pub by_origin: ByOrigin,
    pub strings_with_problems: usize,
    pub problems: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileStats {
    pub file: String,
    pub strings: usize,
    pub translated: usize,
    pub untranslated: usize,
    pub percent: f64,
    pub source_chars: usize,
    pub translation_chars: usize,
    pub machine: usize,
    pub edited: usize,
    pub adopted: usize,
    pub strings_with_problems: usize,
}

impl Stats {
    fn add(&mut self, s: &GameString) {
        self.strings += 1;
        self.source_chars += s.source.chars().count();

        let translated = s
            .translation
            .as_deref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
        if translated {
            self.translated += 1;
            self.translation_chars += s
                .translation
                .as_deref()
                .map(|t| t.chars().count())
                .unwrap_or(0);
        } else {
            self.untranslated += 1;
        }

        match s.origin {
            Origin::None => self.by_origin.none += 1,
            Origin::Machine => self.by_origin.machine += 1,
            Origin::Edited => self.by_origin.edited += 1,
            Origin::Adopted => self.by_origin.adopted += 1,
        }

        if !s.problems.is_empty() {
            self.strings_with_problems += 1;
        }
        for problem in &s.problems {
            *self.problems.entry(problem.clone()).or_insert(0) += 1;
        }
    }

    fn finish(mut self) -> Self {
        self.percent = percent(self.translated, self.strings);
        self
    }
}

pub fn percent(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((part as f64) * 1000.0 / total as f64).round() / 10.0
    }
}

pub fn totals(table: &StringTable) -> Stats {
    let mut stats = Stats::default();
    for s in &table.strings {
        stats.add(s);
    }
    stats.finish()
}

/// The source file part of a string key (`Map001.json#e1/p0/i3` → `Map001.json`).
pub fn file_of(key: &str) -> &str {
    key.split('#').next().unwrap_or(key)
}

pub fn file_stats(table: &StringTable) -> BTreeMap<String, Stats> {
    let mut map: BTreeMap<String, Stats> = BTreeMap::new();
    for s in &table.strings {
        map.entry(file_of(&s.key).to_string()).or_default().add(s);
    }
    for stats in map.values_mut() {
        let done = std::mem::take(stats);
        *stats = done.finish();
    }
    map
}

pub fn file_rows(table: &StringTable) -> Vec<FileStats> {
    file_stats(table)
        .into_iter()
        .map(|(file, stats)| file_row(file, &stats))
        .collect()
}

pub fn file_row(file: String, stats: &Stats) -> FileStats {
    FileStats {
        file,
        strings: stats.strings,
        translated: stats.translated,
        untranslated: stats.untranslated,
        percent: stats.percent,
        source_chars: stats.source_chars,
        translation_chars: stats.translation_chars,
        machine: stats.by_origin.machine,
        edited: stats.by_origin.edited,
        adopted: stats.by_origin.adopted,
        strings_with_problems: stats.strings_with_problems,
    }
}

pub fn file_names(table: &StringTable) -> BTreeSet<String> {
    table
        .strings
        .iter()
        .map(|s| file_of(&s.key).to_string())
        .collect()
}

/// Resolve a file name: exact, case-insensitive, then unique suffix.
pub fn resolve_file(table: &StringTable, query: &str) -> Result<String, String> {
    let query = query.trim();
    let query = query.split('#').next().unwrap_or(query);
    let names = file_names(table);

    if names.contains(query) {
        return Ok(query.to_string());
    }

    let lower = query.to_lowercase();
    let exact_ci: Vec<&String> = names.iter().filter(|n| n.to_lowercase() == lower).collect();
    match exact_ci.as_slice() {
        [one] => return Ok((*one).clone()),
        [] => {}
        _ => return Err(ambiguous_file(query, &exact_ci)),
    }

    let suffix: Vec<&String> = names
        .iter()
        .filter(|n| n.to_lowercase().ends_with(&lower))
        .collect();
    match suffix.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "File `{query}` is not part of this project. Known files ({}): {}",
            names.len(),
            names
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Err(ambiguous_file(query, &suffix)),
    }
}

fn ambiguous_file(query: &str, hits: &[&String]) -> String {
    format!(
        "File `{query}` is ambiguous. Matches: {}",
        hits.iter()
            .take(20)
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

// ─── Glossary ────────────────────────────────────────────────────────────

pub fn glossary_summary(project: &ProjectEntry) -> Value {
    let Some(path) = prepare_glossary_path(project) else {
        return json!({"available": false});
    };
    if !path.is_file() {
        return json!({"available": false, "path": path});
    }
    match mima_core::glossary::load_glossary(&path) {
        Ok(g) => json!({
            "available": true,
            "path": path,
            "entries": g.entries.len(),
        }),
        Err(e) => json!({
            "available": true,
            "path": path,
            "error": e.to_string(),
        }),
    }
}

pub fn load_glossary(project: &ProjectEntry) -> Result<mima_core::Glossary, String> {
    let path = prepare_glossary_path(project).ok_or_else(|| {
        format!(
            "project \"{}\" has no id or game path; cannot locate its glossary",
            project.name
        )
    })?;
    if !path.is_file() {
        return Ok(mima_core::Glossary::default());
    }
    mima_core::glossary::load_glossary(&path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_rounds_to_one_decimal() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(0, 10), 0.0);
        assert_eq!(percent(1, 3), 33.3);
        assert_eq!(percent(3, 3), 100.0);
    }

    #[test]
    fn file_of_stops_at_hash() {
        assert_eq!(file_of("Map001.json#e1/p0/i2"), "Map001.json");
        assert_eq!(file_of("bookshelf/lore.txt#L3"), "bookshelf/lore.txt");
        assert_eq!(file_of("System.json"), "System.json");
    }

    fn table(keys: &[&str]) -> StringTable {
        StringTable {
            strings: keys
                .iter()
                .map(|key| GameString {
                    key: (*key).to_string(),
                    source: "source".into(),
                    translation: None,
                    origin: Origin::None,
                    keep: Vec::new(),
                    problems: Vec::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn resolve_file_exact_ci_and_suffix() {
        let t = table(&["Map001.json#a", "Map011.json#a", "bookshelf/lore.txt#L1"]);
        assert_eq!(resolve_file(&t, "Map001.json").unwrap(), "Map001.json");
        assert_eq!(resolve_file(&t, "map001.json").unwrap(), "Map001.json");
        assert_eq!(
            resolve_file(&t, "bookshelf/lore.txt").unwrap(),
            "bookshelf/lore.txt"
        );
        assert!(resolve_file(&t, "1.json").is_err(), "suffix must be unique");
        assert!(resolve_file(&t, "missing.json").is_err());
    }
}
