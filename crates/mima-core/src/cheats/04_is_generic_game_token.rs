fn is_generic_game_token(raw: &str) -> bool {
    let trimmed = raw.trim();
    let norm = normalize_game_token(trimmed);
    if norm.len() < 4 || !trimmed.chars().any(|c| c.is_alphabetic()) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() > 1 && bytes[0] == b'v' && bytes[1].is_ascii_digit() {
        return true;
    }
    matches!(
        norm.as_str(),
        "game"
            | "games"
            | "data"
            | "www"
            | "bin"
            | "binaries"
            | "win64"
            | "win32"
            | "steam"
            | "xlibrary"
            | "demo"
            | "build"
            | "release"
            | "windows"
            | "linux"
            | "pc"
            | "mima"
            | "prefix"
            | "default"
            | "drivec"
            | "programfiles"
            | "programfilesx86"
            | "users"
            | "steamuser"
            | "localappdata"
            | "appdata"
            | "roaming"
            | "locallow"
            | "temp"
            | "saves"
            | "save"
    )
}

/// Collect normalized identifiers for a game: product/exe/folder names
/// (strong) and companies (weak, from Unity app.info).
fn collect_game_save_tokens(root: &Path) -> (HashSet<String>, HashSet<String>) {
    let mut strong = HashSet::new();
    let mut company = HashSet::new();
    let mut add_strong = |raw: &str| {
        if !is_generic_game_token(raw) {
            strong.insert(normalize_game_token(raw));
        }
    };
    let mut add_company = |raw: &str| {
        if !is_generic_game_token(raw) {
            let norm = normalize_game_token(raw);
            if norm.len() >= 3 {
                company.insert(norm);
            }
        }
    };
    if let Some(name) = root.file_name() {
        add_strong(&name.to_string_lossy());
    }
    let mut ancestor = root.parent();
    for _ in 0..2 {
        let Some(parent) = ancestor else { break };
        if let Some(name) = parent.file_name() {
            add_strong(&name.to_string_lossy());
        }
        ancestor = parent.parent();
    }
    for exe in crate::launcher::find_executables(root) {
        if let Some(stem) = exe.file_stem() {
            add_strong(&stem.to_string_lossy());
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with("_data") && name.len() > 5 {
                add_strong(&name[..name.len() - 5]);
                if let Ok(info) = std::fs::read_to_string(path.join("app.info")) {
                    let lines: Vec<&str> = info
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect();
                    if let Some(company_line) = lines.first() {
                        add_company(company_line);
                    }
                    if let Some(product_line) = lines.get(1) {
                        add_strong(product_line);
                    }
                }
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if let Some(name) = value.get("name").and_then(Value::as_str) {
                add_strong(name);
            }
            if let Some(title) = value
                .get("window")
                .and_then(|w| w.get("title"))
                .and_then(Value::as_str)
            {
                add_strong(title);
            }
        }
    }
    (strong, company)
}

fn prefix_component_score(
    component: &str,
    strong: &HashSet<String>,
    company: &HashSet<String>,
) -> i32 {
    let norm = normalize_game_token(component);
    if norm.len() < 3 {
        return 0;
    }
    if strong.contains(&norm) {
        return 12;
    }
    if company.contains(&norm) {
        return 2;
    }
    if norm.len() >= 6 {
        for token in strong {
            if token.len() >= 6 && (norm.starts_with(token) || norm.ends_with(token)) {
                return 5;
            }
        }
    }
    0
}

struct PrefixSaveCandidate {
    score: i32,
    mtime: u128,
    path: PathBuf,
}

fn prefix_save_file_score(path: &Path, path_score: i32) -> i32 {
    let mut score = path_score;
    let full = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if full.contains("/gamedata/runtime") {
        score += 18;
    }
    for marker in [
        "/save/",
        "/saves/",
        "/savedata/",
        "/save data/",
        "/saved games/",
        "/savefiles/",
        "/save_files/",
        "/slots/",
        "/persistent/",
    ] {
        if full.contains(marker) {
            score += 14;
        }
    }
    if full.contains("/runtime/") {
        score += 6;
    }
    for bad in [
        "/steamcloud",
        "/cielos_state",
        "/mediastate",
        "/cache/",
        "/logs/",
        "/crash",
        "/shadercache",
        "/settings/",
        "/config/",
        "/preferences/",
    ] {
        if full.contains(bad) {
            score -= 28;
        }
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "sav" | "rpgsave" | "rmmzsave" | "es3" | "ksd" | "kdt" | "save"
    ) {
        score += 8;
    }
    for needle in [
        "save",
        "autosave",
        "quicksave",
        "savegame",
        "progression",
        "progress",
        "slot",
        "player",
        "playerdata",
        "stats",
        "missions",
        "diary",
        "inventory",
        "world",
        "profile",
        "persistent",
        "file",
    ] {
        if stem.contains(needle) {
            score += 10;
            break;
        }
    }
    if stem == "progression"
        || stem.starts_with("save")
        || stem.starts_with("autosave")
        || stem.starts_with("slot")
    {
        score += 4;
    }
    for needle in [
        "config",
        "settings",
        "preferences",
        "manifest",
        "metadata",
        "state",
        "sync",
        "prewarm",
        "index",
        "cache",
        "readme",
    ] {
        if stem.contains(needle) {
            score -= 16;
            break;
        }
    }
    score
}

const PREFIX_SKIP_DIRS: &[&str] = &[
    "cache",
    "caches",
    "crashdumps",
    "shadercache",
    "gpucache",
    "logs",
    "temp",
    "tmp",
    "inetcache",
    "history",
    "microsoft",
    "windows",
    "dxvk",
    "nvidia",
    "connecteddevicesplatform",
    "packages",
    "programs",
    "comms",
    "templates",
    "google",
    "mozilla",
    "node_modules",
    "gtk-3.0",
    "gstreamer-1.0",
    "d3dscache",
];

fn walk_prefix_save_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    path_score: i32,
    strong_hit: bool,
    strong: &HashSet<String>,
    company: &HashSet<String>,
    out: &mut Vec<PrefixSaveCandidate>,
) {
    if depth > max_depth || out.len() >= 5000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let lower = name.to_ascii_lowercase();
            if PREFIX_SKIP_DIRS.contains(&lower.as_str()) {
                continue;
            }
            let component_score = prefix_component_score(&name, strong, company);
            let child_score = path_score + component_score;
            let child_strong = strong_hit || component_score >= 5;
            walk_prefix_save_dir(
                &entry.path(),
                depth + 1,
                max_depth,
                child_score,
                child_strong,
                strong,
                company,
                out,
            );
        } else if file_type.is_file() && strong_hit {
            let path = entry.path();
            if !is_save_candidate(&path) {
                continue;
            }
            let score = prefix_save_file_score(&path, path_score);
            let mtime = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            out.push(PrefixSaveCandidate {
                score,
                mtime,
                path,
            });
        }
    }
}

