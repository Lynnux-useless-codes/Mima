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

