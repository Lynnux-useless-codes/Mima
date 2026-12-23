//! Game launcher ported from `~/Games/Prefix/env.sh`.
//!
//! Builds the same umu-run/Proton environment and bubblewrap sandbox, with
//! support for native launchers (`.sh`, `.py`, executables) as well as Windows
//! `.exe` files, per-launch locale overrides, online/offline sandboxing, NW.js
//! chromium-args patching, and a log file at `~/Games/Prefix/latest.log`.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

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

fn build_bwrap_args(req: &LaunchRequest, home: &Path, prefix: &Path) -> Vec<String> {
    let opts = &req.bwrap;
    let mut args: Vec<String> = Vec::new();
    if opts.die_with_parent {
        args.push("--die-with-parent".into());
    }
    if opts.unshare_pid {
        args.push("--unshare-pid".into());
    }
    if opts.new_session {
        args.push("--new-session".into());
    }
    args.extend(
        [
            "--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--proc", "/proc",
        ]
        .into_iter()
        .map(String::from),
    );
    if opts.share_tmp {
        add_bind(&mut args, Path::new("/tmp"));
    } else {
        args.extend(["--tmpfs".into(), "/tmp".into()]);
    }
    if opts.x11_socket && Path::new("/tmp/.X11-unix").is_dir() {
        args.extend(
            ["--ro-bind-try", "/tmp/.X11-unix", "/tmp/.X11-unix"]
                .into_iter()
                .map(String::from),
        );
    }
    if opts.runtime_dir {
        let runtime_dir = std::env::var("XDG_RUNTIME_DIR")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                #[cfg(unix)]
                let uid = unsafe { libc::getuid() };
                #[cfg(not(unix))]
                let uid = 1000u32;
                PathBuf::from(format!("/run/user/{uid}"))
            });
        if runtime_dir.is_dir() {
            let text = runtime_dir.to_string_lossy().into_owned();
            args.extend(["--bind".into(), text.clone(), text]);
        }
    }
    if opts.unshare_ipc {
        args.push("--unshare-ipc".into());
    }
    if opts.unshare_uts {
        args.push("--unshare-uts".into());
    }
    if !req.online {
        args.push("--unshare-net".into());
    }

    let umu_local = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("umu");
    let umu_cache = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cache"))
        .join("umu");

    add_bind(&mut args, &req.game_dir);
    add_bind(&mut args, &lexical_normalize(prefix));
    add_bind(&mut args, &umu_local);
    add_bind(&mut args, &umu_cache);
    add_bind(&mut args, &home.join(".cache/protonfixes"));
    add_bind(&mut args, &home.join(".cache/mesa_shader_cache"));
    add_bind(&mut args, &home.join(".cache/nvidia"));
    add_bind(&mut args, &home.join(".nv"));
    add_bind(&mut args, &home.join(".config/umu"));
    add_bind(&mut args, &home.join(".renpy"));
    add_bind(&mut args, &home.join("Games/Prefix/ErrorLogs"));
    if opts.writable_home {
        add_bind(&mut args, home);
    }
    args
}

fn apply_locale_env(env: &mut Vec<(String, String)>, locale: Option<&str>) {
    if let Some(locale) = locale.map(str::trim).filter(|l| !l.is_empty()) {
        env.push(("LANG".into(), locale.to_string()));
        env.push(("LC_ALL".into(), locale.to_string()));
    }
}

fn resolve_launch_prefix(req: &LaunchRequest, home: &Path) -> PathBuf {
    if let Some(raw) = req.prefix.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        return expand_home(raw, home);
    }
    env_path_or(
        "WINEPREFIX",
        home.join("Games/Prefix/Mima/default"),
        home,
    )
}

/// Expand a configured path against the current user's home directory and
/// return it as an absolute/usable path even if the folder does not exist yet.
pub fn resolve_home_path(raw: &str) -> Result<PathBuf, String> {
    let home = home_dir()?;
    let expanded = expand_home(raw, &home);
    if expanded.is_absolute() {
        Ok(expanded)
    } else {
        Err(format!("path must be absolute or start with ~/: {raw}"))
    }
}

/// Sanitized directory name for a game's own Mima prefix.
pub fn sanitize_prefix_id(raw: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '.' {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    let out = out
        .trim_matches(|c| c == '_' || c == '.')
        .to_string();
    let out: String = out.chars().take(80).collect();
    if out.is_empty() {
        "game".into()
    } else {
        out
    }
}

fn dlsite_code_in(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() < 7 {
            continue;
        }
        let upper = token.to_ascii_uppercase();
        let prefix = &upper[..2];
        if matches!(prefix, "RJ" | "VJ" | "RE" | "RG")
            && upper[2..].bytes().all(|b| b.is_ascii_digit())
        {
            return Some(upper);
        }
    }
    None
}

/// Derive a stable folder id for a game's own prefix. Prefers a Steam app id
/// (`steam_appid.txt`) or a DLsite code found in the path/name, then Mima's
/// project id when the game folder belongs to a known project, and finally
/// falls back to the sanitized game name.
pub fn game_prefix_id(game_dir: &Path, name: &str, project_id: Option<&str>) -> String {
    if let Ok(text) = std::fs::read_to_string(game_dir.join("steam_appid.txt")) {
        let id = text.trim();
        if !id.is_empty() && id.len() <= 24 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return format!("steam-{}", id.to_ascii_lowercase());
        }
    }
    if let Some(code) = dlsite_code_in(name).or_else(|| dlsite_code_in(&game_dir.to_string_lossy())) {
        return code.to_ascii_lowercase();
    }
    if let Some(id) = project_id.map(str::trim).filter(|id| !id.is_empty()) {
        return sanitize_prefix_id(id);
    }
    let fallback = name.trim();
    if !fallback.is_empty() {
        return sanitize_prefix_id(fallback);
    }
    game_dir
        .file_name()
        .map(|n| sanitize_prefix_id(&n.to_string_lossy()))
        .unwrap_or_else(|| "game".into())
}

/// Direct (non-Proton) games such as Ren'Py's `.sh` launcher use SDL audio,
/// which dlopens libpulse-simple/libpipewire/libasound at runtime. On NixOS
/// those libraries are not in the default loader search path, so add the
/// system profile's lib directory to the launch environment.
fn launch_ld_library_path() -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Ok(existing) = std::env::var("LD_LIBRARY_PATH") {
        for part in existing.split(':') {
            let part = part.trim();
            if !part.is_empty() && !parts.iter().any(|p| p == part) {
                parts.push(part.to_string());
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let system_lib = Path::new("/run/current-system/sw/lib");
        if system_lib.is_dir() {
            let text = system_lib.to_string_lossy().into_owned();
            if !parts.iter().any(|p| p == &text) {
                parts.push(text);
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(":"))
    }
}

/// Build the shell-equivalent launch plan for a `.exe`, `.sh`, `.py`, or
/// native game executable without spawning anything.
pub fn build_launch_plan(req: &LaunchRequest) -> Result<LaunchPlan, String> {
    if !req.game_dir.is_dir() {
        return Err(format!(
            "game folder does not exist: {}",
            req.game_dir.display()
        ));
    }
    let game_dir = std::fs::canonicalize(&req.game_dir)
        .map_err(|e| format!("cannot resolve game folder: {e}"))?;
    let executable = std::fs::canonicalize(&req.executable)
        .map_err(|e| format!("cannot resolve executable {}: {e}", req.executable.display()))?;
    if !executable.is_file() {
        return Err(format!("executable is not a file: {}", executable.display()));
    }
    if !executable.starts_with(&game_dir) {
        return Err(format!(
            "executable {} is outside game folder {}",
            executable.display(),
            game_dir.display()
        ));
    }

    let home = home_dir()?;
    let prefix = resolve_launch_prefix(req, &home);
    let proton = env_path_or(
        "PROTONPATH",
        home.join(".steam/root/compatibilitytools.d/GE-Proton11-1"),
        &home,
    );
    let gameid = std::env::var("GAMEID")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "umu-unity-shared".into());
    let log_file = match std::env::var("LOG_FILE") {
        Ok(v) if !v.trim().is_empty() => expand_home(&v, &home),
        _ => home.join("Games/Prefix/latest.log"),
    };

    let prefix_text = prefix.to_string_lossy().into_owned();
    let proton_text = proton.to_string_lossy().into_owned();
    let mut env: Vec<(String, String)> = vec![
        ("WINEPREFIX".into(), prefix_text),
        ("PROTONPATH".into(), proton_text),
        ("GAMEID".into(), gameid),
        ("UNITY_DISABLE_DXVA".into(), "1".into()),
        // A TMPDIR inherited from a build shell (e.g. Nix's /tmp/nix-shell.*)
        // does not exist inside bwrap's private /tmp, which makes Steam's
        // pressure-vessel fail to create platform/locale temp dirs and leaves
        // Wine/NW.js running without ever opening a window. Always point temp
        // paths at /tmp, which exists both inside bwrap and on the host.
        ("TMPDIR".into(), "/tmp".into()),
        ("TMP".into(), "/tmp".into()),
        ("TEMP".into(), "/tmp".into()),
        ("TEMPDIR".into(), "/tmp".into()),
    ];
    apply_locale_env(&mut env, req.locale.as_deref());
    if let Some(ld_path) = launch_ld_library_path() {
        env.push(("LD_LIBRARY_PATH".into(), ld_path));
    }

    let ext = executable
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let exe_str = executable.to_string_lossy().into_owned();
    let extra: Vec<String> = req.args.clone();

    let is_wine_exe = ext == "exe";
    let target_command: Vec<String> = if is_wine_exe {
        let umu = resolve_tool("umu-run", &home)?;
        let mut command = vec![umu, exe_str];
        command.extend(extra.iter().cloned());
        command
    } else if ext == "sh" {
        let mut command = if is_executable_file(&executable) {
            vec![exe_str]
        } else {
            let sh = if Path::new("/bin/sh").is_file() {
                "/bin/sh".to_string()
            } else {
                resolve_tool("sh", &home)?
            };
            vec![sh, exe_str]
        };
        command.extend(extra.iter().cloned());
        command
    } else if ext == "py" {
        let python = resolve_tool("python3", &home)?;
        let mut command = vec![python, exe_str];
        command.extend(extra.iter().cloned());
        command
    } else if matches!(ext.as_str(), "appimage" | "x86_64" | "x64" | "bin" | "run")
        || ext.is_empty()
    {
        if !is_executable_file(&executable) {
            return Err(format!(
                "{} is not marked executable",
                executable.display()
            ));
        }
        let mut command = vec![exe_str];
        command.extend(extra.iter().cloned());
        command
    } else {
        return Err(format!(
            "unsupported launch executable type `.{}` (choose .exe, .sh, .py, or a native executable)",
            ext
        ));
    };

    let (program, args) = if req.raw {
        let mut it = target_command.into_iter();
        let program = it
            .next()
            .ok_or_else(|| "empty launch command".to_string())?;
        (program, it.collect::<Vec<_>>())
    } else {
        let bwrap = resolve_tool("bwrap", &home)?;
        let mut args = build_bwrap_args(&req, &home, &prefix);
        args.extend(target_command);
        (bwrap, args)
    };

    Ok(LaunchPlan {
        program,
        args,
        env,
        cwd: executable
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(game_dir),
        log_file,
    })
}

/// Patch an NW.js / RPG Maker `package.json` in place like env.sh does for
/// Chromium software-GL/media flags. Returns true when the file changed.
pub fn patch_nwjs_chromium_args(game_dir: &Path) -> Result<bool, String> {
    let package = game_dir.join("package.json");
    if !package.is_file() || !game_dir.join("nw.dll").is_file() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(&package)
        .map_err(|e| format!("cannot read {}: {e}", package.display()))?;
    let parse_text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let title = serde_json::from_str::<Value>(parse_text)
        .ok()
        .and_then(|v| {
            v.get("window")
                .and_then(|w| w.get("title"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let old_swiftshader = game_dir.join("swiftshader/libGLESv2.dll").is_file()
        && !game_dir.join("swiftshader/vk_swiftshader.dll").is_file();

    let key_pattern = "\"chromium-args\"";
    let Some(key_pos) = text.find(key_pattern) else {
        return Ok(false);
    };
    let after_key = key_pos + key_pattern.len();
    let bytes = text.as_bytes();
    let Some(colon_rel) = text[after_key..].find(':') else {
        return Ok(false);
    };
    let mut p = after_key + colon_rel + 1;
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    if p >= bytes.len() || bytes[p] != b'"' {
        return Ok(false);
    }
    let quote_start = p;
    p += 1;
    let mut escaped = false;
    while p < bytes.len() {
        let b = bytes[p];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            break;
        }
        p += 1;
    }
    if p >= bytes.len() || bytes[p] != b'"' {
        return Ok(false);
    }
    let quote_end = p;
    let old_args = &text[quote_start + 1..quote_end];
    let new_args = patch_chromium_args_string(old_args, &title, old_swiftshader);
    if new_args == old_args {
        return Ok(false);
    }
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str(&text[..=quote_start]);
    out.push_str(&new_args);
    out.push_str(&text[quote_end..]);
    std::fs::write(&package, out)
        .map_err(|e| format!("cannot write {}: {e}", package.display()))?;
    Ok(true)
}

fn patch_chromium_args_string(raw: &str, title: &str, old_swiftshader: bool) -> String {
    let leading: String = raw.chars().take_while(|c| c.is_whitespace()).collect();
    let mut tokens: Vec<String> = raw
        .split_whitespace()
        .map(str::to_string)
        .collect();
    tokens.retain(|t| t != "--in-process-gpu");

    let legend = title.contains("エロ娘LEGEND");
    if legend {
        if !tokens.iter().any(|t| t == "--in-process-gpu") {
            tokens.push("--in-process-gpu".into());
        }
    } else if old_swiftshader {
        tokens.retain(|t| t != "--use-angle=swiftshader" && t != "--use-gl=angle");
        if !tokens
            .iter()
            .any(|t| t == "--disable-accelerated-video-decode")
        {
            tokens.push("--disable-accelerated-video-decode".into());
        }
    } else {
        for flag in [
            "--use-gl=angle",
            "--use-angle=swiftshader",
            "--disable-accelerated-video-decode",
        ] {
            if !tokens.iter().any(|t| t == flag) {
                tokens.push(flag.into());
            }
        }
    }

    let needed = [
        "AudioDuckingWin",
        "GlobalMediaControls",
        "InternalMediaSession",
        "MediaSessionService",
        "SystemMediaControls",
        "WebAppSystemMediaControls",
    ];
    if let Some(idx) = tokens
        .iter()
        .position(|t| t.starts_with("--disable-features="))
    {
        let existing = &tokens[idx]["--disable-features=".len()..];
        let mut features: BTreeSet<String> = existing
            .split(',')
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect();
        let before_len = features.len();
        for f in needed {
            features.insert(f.to_string());
        }
        if features.len() != before_len {
            tokens[idx] = format!(
                "--disable-features={}",
                features.into_iter().collect::<Vec<_>>().join(",")
            );
        }
    } else {
        tokens.push(format!(
            "--disable-features={}",
            needed.join(",")
        ));
    }
    format!("{leading}{}", tokens.join(" "))
}

/// Spawn a game using the ported env.sh plan. The child starts in its own
/// process group so the UI can terminate the whole sandbox later.
pub fn spawn_game(req: &LaunchRequest) -> Result<SpawnedGame, String> {
    let home = home_dir()?;
    let prefix = resolve_launch_prefix(req, &home);
    std::fs::create_dir_all(&prefix)
        .map_err(|e| format!("cannot create Wine prefix {}: {e}", prefix.display()))?;
    let plan = build_launch_plan(req)?;
    // env.sh patches NW.js package.json after cd'ing into the game directory.
    patch_nwjs_chromium_args(&plan.cwd)?;
    if let Some(parent) = plan.log_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create log folder {}: {e}", parent.display()))?;
    }
    let log = File::create(&plan.log_file)
        .map_err(|e| format!("cannot create log file {}: {e}", plan.log_file.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|e| format!("cannot duplicate log handle: {e}"))?;

    let mut command = Command::new(&plan.program);
    command
        .args(&plan.args)
        .current_dir(&plan.cwd)
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let child = command.spawn().map_err(|e| {
        format!(
            "failed to launch `{}` from {}: {e}",
            plan.program,
            plan.cwd.display()
        )
    })?;
    let pid = child.id();
    let display_command = if plan.args.is_empty() {
        plan.program.clone()
    } else {
        format!("{} {}", plan.program, plan.args.join(" "))
    };
    Ok(SpawnedGame {
        child,
        pid,
        log_file: plan.log_file,
        command: display_command,
    })
}

/// Write a small launch note to the log file (useful before a game produces
/// its own output).
pub fn append_log_note(log_file: &Path, text: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file)
    {
        let _ = writeln!(file, "{text}");
    }
}

/// Return a file's modified time, used by tests and callers that watch logs.
pub fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A PID plus its Linux `/proc/<pid>/stat` start time, so a later signal never
/// hits an unrelated process that reused the PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackedProcess {
    pub pid: u32,
    pub start_time: u64,
}

/// Read the Linux process start time (field 22 of `/proc/<pid>/stat`).
#[cfg(target_os = "linux")]
pub fn process_start_time(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = text.rfind(')')?;
    let rest = text.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // After comm: state(3) is fields[0], so starttime(22) is fields[19].
    fields.get(19)?.parse::<u64>().ok()
}

#[cfg(not(target_os = "linux"))]
pub fn process_start_time(_pid: u32) -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn read_proc_stat(pid: u32) -> Option<(u32, u64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = text.rfind(')')?;
    let rest = text.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ppid = fields.get(1)?.parse::<u32>().ok()?;
    let start_time = fields.get(19)?.parse::<u64>().ok()?;
    Some((ppid, start_time))
}

/// Snapshot every process in the tree rooted at `root_pid`, deepest first so
/// graceful signals can reach children before their launcher exits. This walks
/// `/proc` PPid links directly, so it also finds children that called
/// `setsid()` (`--new-session`) and are no longer in the launcher's process
/// group.
#[cfg(target_os = "linux")]
pub fn process_tree(root_pid: u32) -> Vec<TrackedProcess> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let mut stats: HashMap<u32, (u32, u64)> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(text) = name.to_str() else { continue };
            let Ok(pid) = text.parse::<u32>() else { continue };
            if let Some(ppid_start) = read_proc_stat(pid) {
                stats.insert(pid, ppid_start);
            }
        }
    }
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&pid, &(ppid, _)) in &stats {
        children.entry(ppid).or_default().push(pid);
    }
    let mut order: Vec<(u32, u64)> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    queue.push_back(root_pid);
    while let Some(pid) = queue.pop_front() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(&(_, start_time)) = stats.get(&pid) {
            order.push((pid, start_time));
        }
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if !seen.contains(&kid) {
                    queue.push_back(kid);
                }
            }
        }
    }
    // Breadth-first order has ancestors before descendants; reverse it.
    order.reverse();
    order
        .into_iter()
        .map(|(pid, start_time)| TrackedProcess { pid, start_time })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn process_tree(_root_pid: u32) -> Vec<TrackedProcess> {
    Vec::new()
}

/// Send `signal` to every tracked process that is still the same process
/// (matching start time). Ignores processes that already exited.
pub fn signal_process_tree(targets: &[TrackedProcess], signal: i32) {
    #[cfg(unix)]
    for target in targets {
        if process_start_time(target.pid) == Some(target.start_time) {
            unsafe {
                libc::kill(target.pid as i32, signal);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (targets, signal);
}

/// Ask Hyprland for a mapped window owned by any process in the tree rooted
/// at `root_pid`. Returns its title (or class when the title is empty).
/// Returns None when no window has appeared yet or `hyprctl` is unavailable.
pub fn detect_game_window(root_pid: u32) -> Option<String> {
    let tracked = process_tree(root_pid);
    if tracked.is_empty() {
        return None;
    }
    let pids: std::collections::HashSet<u32> = tracked.into_iter().map(|t| t.pid).collect();
    let output = Command::new("hyprctl")
        .args(["clients", "-j"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let clients: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
    for client in clients {
        let Some(pid) = client.get("pid").and_then(Value::as_u64).map(|p| p as u32) else {
            continue;
        };
        if !pids.contains(&pid) {
            continue;
        }
        if client.get("mapped").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        if client.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let title = client
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !title.is_empty() {
            return Some(title.to_string());
        }
        let class = client
            .get("class")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !class.is_empty() {
            return Some(class.to_string());
        }
        return Some("game window".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-launcher-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_exec(path: &Path, data: &str) {
        std::fs::write(path, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// Install fake tool paths for this test thread so launch-plan tests do
    /// not require host-installed bubblewrap/umu-run/python3.
    struct FakeTools {
        dir: PathBuf,
    }

    impl Drop for FakeTools {
        fn drop(&mut self) {
            TEST_TOOL_OVERRIDES.with(|m| m.borrow_mut().clear());
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fake_tools(names: &[&str]) -> FakeTools {
        let dir = temp_dir("fake-tools");
        let mut map = std::collections::HashMap::new();
        for name in names {
            let path = dir.join(name);
            write_exec(&path, "#!/bin/sh\nexit 0\n");
            map.insert((*name).to_string(), path.to_string_lossy().into_owned());
        }
        TEST_TOOL_OVERRIDES.with(|m| *m.borrow_mut() = map);
        FakeTools { dir }
    }

    #[test]
    fn finds_and_sorts_game_executables() {
        let dir = temp_dir("find");
        std::fs::write(dir.join("Game.exe"), b"exe").unwrap();
        std::fs::write(dir.join("HelperTool.exe"), b"exe").unwrap();
        std::fs::write(dir.join("unins000.exe"), b"exe").unwrap();
        std::fs::write(dir.join("UnityCrashHandler64.exe"), b"exe").unwrap();
        std::fs::write(dir.join("launch.sh"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("game.py"), "print(1)\n").unwrap();
        std::fs::write(dir.join("readme.txt"), "no").unwrap();
        let found = find_executables(&dir);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.first().map(String::as_str), Some("Game.exe"));
        assert!(names.contains(&"HelperTool.exe".to_string()));
        assert!(names.contains(&"launch.sh".to_string()));
        assert!(names.contains(&"game.py".to_string()));
        assert!(!names.contains(&"unins000.exe".to_string()));
        assert!(!names.contains(&"UnityCrashHandler64.exe".to_string()));
        assert!(!names.contains(&"readme.txt".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_exe_plan_with_bwrap_umu_locale_and_network_toggle() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("exe-plan");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe.clone(),
            args: vec!["--extra".into()],
            locale: Some("ja_JP.UTF-8".into()),
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        assert!(plan.program.ends_with("bwrap"), "{}", plan.program);
        let args = plan.args.join(" ");
        for needle in [
            "--die-with-parent",
            "--unshare-pid",
            "--new-session",
            "--ro-bind / /",
            "--dev-bind /dev /dev",
            "--proc /proc",
            "--tmpfs /tmp",
            "--unshare-net",
            "umu-run",
            &exe.to_string_lossy(),
            "--extra",
        ] {
            assert!(args.contains(needle), "missing {needle:?} in {args}");
        }
        assert_eq!(plan.cwd, dir.canonicalize().unwrap());
        assert_eq!(plan.log_file.file_name().unwrap(), "latest.log");
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert_eq!(env["LANG"], "ja_JP.UTF-8");
        assert_eq!(env["LC_ALL"], "ja_JP.UTF-8");
        assert_eq!(env["UNITY_DISABLE_DXVA"], "1");
        assert_eq!(env["GAMEID"], "umu-unity-shared");
        assert!(env["WINEPREFIX"].ends_with("Games/Prefix/Mima/default"));
        assert!(env["PROTONPATH"].ends_with("GE-Proton11-1"));
        assert_eq!(env["TMPDIR"], "/tmp");
        assert_eq!(env["TMP"], "/tmp");
        assert_eq!(env["TEMP"], "/tmp");
        assert_eq!(env["TEMPDIR"], "/tmp");

        let mut online = req.clone();
        online.online = true;
        online.locale = None;
        let plan = build_launch_plan(&online).unwrap();
        assert!(!plan.args.iter().any(|a| a == "--unshare-net"));
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert!(!env.contains_key("LANG"));

        let mut raw = req;
        raw.raw = true;
        let plan = build_launch_plan(&raw).unwrap();
        assert!(plan.program.ends_with("umu-run"), "{}", plan.program);
        assert_eq!(plan.args[0], exe.canonicalize().unwrap().to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_env_exposes_system_audio_libraries_for_direct_games() {
        if !Path::new("/run/current-system/sw/lib").is_dir() {
            return;
        }
        let _tools = fake_tools(&["bwrap"]);
        let dir = temp_dir("audio-env");
        let sh = dir.join("Launch.sh");
        write_exec(&sh, "#!/bin/sh\nexit 0\n");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: sh,
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        let ld = env
            .get("LD_LIBRARY_PATH")
            .expect("LD_LIBRARY_PATH set for direct launches");
        assert!(
            ld.split(':').any(|p| p == "/run/current-system/sw/lib"),
            "missing system lib dir in {ld}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_shell_python_and_native_plans_in_bwrap() {
        let _tools = fake_tools(&["bwrap", "python3"]);
        let dir = temp_dir("native-plan");
        let sh = dir.join("Launch.sh");
        write_exec(&sh, "#!/bin/sh\necho hi\n");
        let py = dir.join("Game.py");
        write_exec(&py, "print('hi')\n");
        let native = dir.join("Runner.x86_64");
        write_exec(&native, "ELF");
        for (exe, expected) in [
            (&sh, sh.to_string_lossy().into_owned()),
            (&py, "python3".to_string()),
            (&native, native.to_string_lossy().into_owned()),
        ] {
            let req = LaunchRequest {
                game_dir: dir.clone(),
                executable: exe.clone(),
                args: vec!["arg1".into()],
                locale: Some("en_US.UTF-8".into()),
                online: false,
                raw: false,
                prefix: None,
                bwrap: BwrapOptions::default(),
            };
            let plan = build_launch_plan(&req).unwrap();
            assert!(plan.program.ends_with("bwrap"));
            let joined = plan.args.join(" ");
            assert!(joined.contains("--unshare-net"), "{joined}");
            assert!(joined.contains(&expected), "expected {expected:?} in {joined}");
            assert!(joined.ends_with("arg1"), "{joined}");
            let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
            assert_eq!(env["LANG"], "en_US.UTF-8");
        }
        // Non-executable shell script falls back to /bin/sh.
        std::fs::write(&sh, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sh, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let plan = build_launch_plan(&LaunchRequest {
            game_dir: dir.clone(),
            executable: sh.clone(),
            args: vec![],
            locale: None,
            online: true,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        })
        .unwrap();
        let joined = plan.args.join(" ");
        assert!(joined.contains("/bin/sh"), "{joined}");
        assert!(!joined.contains("--unshare-net"), "{joined}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_executable_or_outside_path() {
        let dir = temp_dir("reject");
        let other = temp_dir("reject-other");
        write_exec(&other.join("Other.exe"), "x");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: other.join("Other.exe"),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        assert!(build_launch_plan(&req).is_err());
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: dir.join("missing.exe"),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        assert!(build_launch_plan(&req).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn spawns_shell_script_in_bwrap_and_redirects_to_log() {
        if resolve_tool("bwrap", &home_dir().unwrap()).is_err()
            || !Path::new("/bin/sh").is_file()
        {
            return;
        }
        let dir = temp_dir("spawn");
        let script = dir.join("hello.sh");
        write_exec(&script, "#!/bin/sh\necho sandbox-ok\n");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: script,
            args: vec![],
            locale: Some("en_US.UTF-8".into()),
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let mut spawned = spawn_game(&req).unwrap();
        let log = spawned.log_file.clone();
        let status = spawned.child.wait().unwrap();
        if status.success() {
            let output = std::fs::read_to_string(&log).unwrap_or_default();
            assert!(output.contains("sandbox-ok"), "log: {output}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_bubblewrap_options_toggle_args() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("bwrap-options");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let mut opts = BwrapOptions::default();
        opts.writable_home = true;
        opts.share_tmp = true;
        opts.x11_socket = false;
        opts.runtime_dir = false;
        opts.unshare_pid = false;
        opts.new_session = false;
        opts.die_with_parent = false;
        opts.unshare_ipc = true;
        opts.unshare_uts = true;
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe,
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: opts,
        };
        let plan = build_launch_plan(&req).unwrap();
        let joined = plan.args.join(" ");
        for present in [
            "--bind /tmp /tmp",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-net",
        ] {
            assert!(joined.contains(present), "missing {present:?} in {joined}");
        }
        for absent in [
            "--die-with-parent",
            "--unshare-pid",
            "--new-session",
            "--tmpfs /tmp",
            "--ro-bind-try /tmp/.X11-unix /tmp/.X11-unix",
        ] {
            assert!(!joined.contains(absent), "unexpected {absent:?} in {joined}");
        }
        let home = home_dir().unwrap().to_string_lossy().into_owned();
        assert!(
            joined.contains(&format!("--bind {home} {home}")),
            "missing writable home bind in {joined}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_and_default_prefix_paths_are_expanded_and_bound() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("prefix-plan");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let prefix_dir = dir.join("custom-prefix");
        std::fs::create_dir_all(&prefix_dir).unwrap();

        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe.clone(),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: Some("~/Games/Prefix/Mima/my-game".into()),
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        let home = home_dir().unwrap();
        let expected_home_prefix = home.join("Games/Prefix/Mima/my-game");
        assert_eq!(env["WINEPREFIX"], expected_home_prefix.to_string_lossy());
        if expected_home_prefix.exists() {
            let joined = plan.args.join(" ");
            assert!(joined.contains(&format!(
                "--bind {} {}",
                expected_home_prefix.display(),
                expected_home_prefix.display()
            )));
        }

        let mut req2 = req;
        req2.prefix = Some(prefix_dir.to_string_lossy().into_owned());
        let plan = build_launch_plan(&req2).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert_eq!(env["WINEPREFIX"], prefix_dir.to_string_lossy());
        let joined = plan.args.join(" ");
        let pstr = prefix_dir.to_string_lossy();
        assert!(joined.contains(&format!("--bind {pstr} {pstr}")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_prefix_id_prefers_known_ids_and_sanitizes_names() {
        let dir = temp_dir("prefix-id");
        assert_eq!(
            game_prefix_id(&dir, "My Cool Game!", None),
            "my_cool_game"
        );
        assert_eq!(
            game_prefix_id(&dir, "Fancy Game", Some("m123abc")),
            "m123abc"
        );
        assert_eq!(
            game_prefix_id(&dir, "RJ01452935 Something", None),
            "rj01452935"
        );
        std::fs::write(dir.join("steam_appid.txt"), "123456\n").unwrap();
        assert_eq!(
            game_prefix_id(&dir, "Steam Game", Some("m123")),
            "steam-123456"
        );
        let nested = dir.join("XLibrary/My Game/v1");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            game_prefix_id(&nested, "My Game", None),
            "my_game"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patches_nwjs_chromium_args_like_env_sh() {
        let raw = r#" --disable-features=Foo --some-flag"#;
        let patched = patch_chromium_args_string(raw, "Normal Game", false);
        assert!(patched.contains("--use-gl=angle"));
        assert!(patched.contains("--use-angle=swiftshader"));
        assert!(patched.contains("--disable-accelerated-video-decode"));
        assert!(patched.contains("--disable-features=AudioDuckingWin,Foo,GlobalMediaControls,InternalMediaSession,MediaSessionService,SystemMediaControls,WebAppSystemMediaControls"));
        assert!(!patched.contains("--in-process-gpu"));

        let old = patch_chromium_args_string(" --use-angle=swiftshader --use-gl=angle --in-process-gpu", "Old", true);
        assert!(!old.contains("--use-angle=swiftshader"));
        assert!(!old.contains("--use-gl=angle"));
        assert!(!old.contains("--in-process-gpu"));
        assert!(old.contains("--disable-accelerated-video-decode"));

        let legend = patch_chromium_args_string(" --use-angle=swiftshader --in-process-gpu", "エロ娘LEGEND", false);
        assert!(legend.contains("--in-process-gpu"));
        assert!(legend.contains("--use-angle=swiftshader"));

        // File-level patch only runs when package.json and nw.dll both exist.
        let dir = temp_dir("nwjs");
        std::fs::write(
            dir.join("package.json"),
            "{\n  \"window\": {\"title\": \"Test\"},\n  \"chromium-args\": \" --a --disable-features=X\"\n}\n",
        )
        .unwrap();
        assert!(!patch_nwjs_chromium_args(&dir).unwrap());
        std::fs::write(dir.join("nw.dll"), b"dll").unwrap();
        assert!(patch_nwjs_chromium_args(&dir).unwrap());
        let text = std::fs::read_to_string(dir.join("package.json")).unwrap();
        assert!(text.contains("--use-gl=angle"));
        assert!(text.contains("AudioDuckingWin"));
        assert!(text.contains("--disable-features="));
        assert!(text.contains("\"chromium-args\": \" --a"));
        // Running again is idempotent.
        assert!(!patch_nwjs_chromium_args(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn process_tree_snapshots_and_signals_children() {
        #[cfg(target_os = "linux")]
        {
            if !Path::new("/bin/sh").is_file() {
                return;
            }
            let mut child = Command::new("/bin/sh")
                .args(["-c", "sleep 30 & wait"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let root = child.id();
            let mut tree = Vec::new();
            for _ in 0..40 {
                tree = process_tree(root);
                if tree.len() >= 2 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            assert!(tree.len() >= 2, "expected shell + sleep in {tree:?}");
            assert!(tree.iter().any(|t| t.pid == root));
            assert!(tree.iter().any(|t| t.pid != root));
            // Children are listed before the root so graceful signals can be
            // delivered before the launcher exits.
            assert_eq!(tree.last().map(|t| t.pid), Some(root));
            signal_process_tree(&tree, libc::SIGTERM);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut status = None;
            while std::time::Instant::now() < deadline {
                if let Some(st) = child.try_wait().unwrap() {
                    status = Some(st);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if status.is_none() {
                signal_process_tree(&tree, libc::SIGKILL);
                unsafe {
                    libc::kill(root as i32, libc::SIGKILL);
                }
                let _ = child.wait();
                panic!("process tree did not exit after SIGTERM");
            }
        }
    }
}
