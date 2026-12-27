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
    /// TyranoScript: replace scenario text directly instead of a lang pack.
    #[serde(default)]
    pub force_tyrano_replace: bool,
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

pub fn backup_dir_for(project: &ProjectEntry) -> Option<PathBuf> {
    let location = cache_location();
    for loc in [location, location.other()] {
        if let Some(dir) = cache_dir_for(project, loc) {
            let backup = dir.join("backup");
            if backup.exists() {
                return Some(backup);
            }
        }
    }
    cache_dir_for(project, location).map(|dir| dir.join("backup"))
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

