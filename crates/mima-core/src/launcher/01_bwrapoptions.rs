#[derive(Clone, Debug)]
pub struct BwrapOptions {
    /// Bind the entire home folder read-write inside the sandbox.
    pub writable_home: bool,
    /// Bind host /tmp read-write instead of a private tmpfs.
    pub share_tmp: bool,
    /// Bind /tmp/.X11-unix read-only when present.
    pub x11_socket: bool,
    /// Bind XDG_RUNTIME_DIR (Wayland/PulseAudio/D-Bus sockets).
    pub runtime_dir: bool,
    /// Use a private PID namespace (`--unshare-pid`).
    pub unshare_pid: bool,
    /// Start a new terminal session (`--new-session`).
    pub new_session: bool,
    /// Kill the game when the launcher process exits (`--die-with-parent`).
    pub die_with_parent: bool,
    /// Isolate System V IPC (`--unshare-ipc`).
    pub unshare_ipc: bool,
    /// Isolate hostname/UTS (`--unshare-uts`).
    pub unshare_uts: bool,
}

impl Default for BwrapOptions {
    fn default() -> Self {
        Self {
            writable_home: false,
            share_tmp: false,
            x11_socket: true,
            runtime_dir: true,
            unshare_pid: true,
            new_session: true,
            die_with_parent: true,
            unshare_ipc: false,
            unshare_uts: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LaunchRequest {
    pub game_dir: PathBuf,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub locale: Option<String>,
    pub online: bool,
    pub raw: bool,
    /// Wine prefix path override (app setting or per-game prefix). Supports
    /// `~`/`$HOME`; when None, `WINEPREFIX` or the Mima default is used.
    pub prefix: Option<String>,
    pub bwrap: BwrapOptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub log_file: PathBuf,
}

pub struct SpawnedGame {
    pub child: Child,
    pub pid: u32,
    pub log_file: PathBuf,
    pub command: String,
}

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_string())
}

fn expand_home(raw: &str, home: &Path) -> PathBuf {
    let raw = raw.trim();
    if raw == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.join(rest);
    }
    if raw == "$HOME" || raw == "${HOME}" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("$HOME/").or_else(|| raw.strip_prefix("${HOME}/")) {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn env_path_or(name: &str, default: PathBuf, home: &Path) -> PathBuf {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => expand_home(&v, home),
        _ => default,
    }
}

/// Locate an executable helper by name using PATH plus Mima's standard
/// profile fallbacks. Used by launch planning and the System Check page.
pub fn find_tool(name: &str) -> Result<String, String> {
    let home = home_dir()?;
    resolve_tool(name, &home)
}

/// Resolved Proton runtime folder (`PROTONPATH`, or the default GE-Proton
/// folder under `~/.steam/root/compatibilitytools.d`).
pub fn resolve_proton_dir() -> Result<PathBuf, String> {
    let home = home_dir()?;
    Ok(env_path_or(
        "PROTONPATH",
        home.join(".steam/root/compatibilitytools.d/GE-Proton11-1"),
        &home,
    ))
}

#[cfg(test)]
thread_local! {
    static TEST_TOOL_OVERRIDES: std::cell::RefCell<std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn resolve_tool(name: &str, home: &Path) -> Result<String, String> {
    #[cfg(test)]
    if let Some(path) = TEST_TOOL_OVERRIDES.with(|m| m.borrow().get(name).cloned()) {
        return Ok(path);
    }
    if name.contains('/') {
        return Ok(name.to_string());
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate.to_string_lossy().into_owned());
            }
        }
    }
    let mut fallbacks = vec![
        PathBuf::from("/run/current-system/sw/bin").join(name),
        home.join(".nix-profile/bin").join(name),
        PathBuf::from("/usr/bin").join(name),
        PathBuf::from("/bin").join(name),
    ];
    if let Ok(user) = std::env::var("USER") {
        fallbacks.push(
            PathBuf::from("/etc/profiles/per-user")
                .join(user)
                .join("bin")
                .join(name),
        );
    }
    if let Some(user) = home.file_name() {
        fallbacks.push(
            PathBuf::from("/etc/profiles/per-user")
                .join(user)
                .join("bin")
                .join(name),
        );
    }
    for candidate in fallbacks {
        if candidate.is_file() {
            return Ok(candidate.to_string_lossy().into_owned());
        }
    }
    Err(format!("`{name}` was not found in PATH"))
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn is_helper_executable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("unins")
        || lower.starts_with("uninstall")
        || lower.starts_with("vc_redist")
        || lower.starts_with("vcredist")
        || lower.starts_with("dxsetup")
        || lower.starts_with("dotnet")
        || lower.contains("crashhandler")
        || lower.contains("crashpad")
        || lower.contains("createdump")
        || lower.contains("notification_helper")
        || lower.contains("easyanticheat")
        || lower == "eac_launcher.exe"
}

fn stripped_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Candidate launchable files directly inside a game folder. Filters obvious
/// crash-reporter/installer helpers and sorts the main game executable first.
pub fn find_executables(game_dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(game_dir) else {
        return Vec::new();
    };
    let folder_name = game_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mut found: Vec<(u8, u8, String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || is_helper_executable(&name) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let recognized = matches!(
            ext.as_str(),
            "exe" | "sh" | "py" | "appimage" | "x86_64" | "x64" | "bin" | "run"
        );
        if !recognized && !(ext.is_empty() && is_executable_file(&path)) {
            continue;
        }
        let category = match ext.as_str() {
            "exe" => 0u8,
            "sh" => 1,
            "py" => 2,
            "appimage" | "x86_64" | "x64" | "bin" | "run" => 3,
            _ => 4,
        };
        let stem = stripped_stem(&path);
        let priority = if ext == "exe" && stem == "game" {
            0
        } else if !folder_name.is_empty()
            && (stem == folder_name
                || folder_name.starts_with(&stem)
                || stem.starts_with(&folder_name))
        {
            1
        } else if ext == "exe" {
            2
        } else if !folder_name.is_empty() && stem == folder_name {
            1
        } else {
            3
        };
        found.push((category, priority, name.to_ascii_lowercase(), path));
    }
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    found.into_iter().map(|(_, _, _, path)| path).collect()
}

fn lexical_normalize(path: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(path) {
        return c;
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn add_bind(args: &mut Vec<String>, path: &Path) {
    if path.exists() {
        let text = path.to_string_lossy().into_owned();
        args.push("--bind".into());
        args.push(text.clone());
        args.push(text);
    }
}

