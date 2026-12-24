/// 640×240 demo menu image with baked-in Japanese text for testing OCR and
/// image-text translation.
const DEMO_IMAGE: &[u8] = include_bytes!("../../assets/demo_menu.png");

const DEMO_DIR_PREFIX: &str = "mima-demo-";

/// Create a fresh temporary demo game session under `~/.config/Mima/demo-sessions`.
/// Returns the game root folder (`.../mima-demo-<pid>-<nanos>/Mima Demo Game`)
/// to pass to `open_path`; the whole session folder is removed by
/// [`remove_demo_session`]. Keeping sessions under config (not TMPDIR) avoids
/// Nix shells giving every launch a different private temp directory.
pub fn create_demo_session() -> Result<PathBuf> {
    let sessions = crate::config_dir()
        .context("cannot locate Mima config directory")?
        .join("demo-sessions");
    create_demo_session_in(&sessions)
}

fn create_demo_session_in(sessions: &Path) -> Result<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let session = sessions.join(format!(
        "{DEMO_DIR_PREFIX}{}-{stamp}",
        std::process::id()
    ));
    let dir = session.join("Mima Demo Game");
    write_demo_game(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

/// Remove the temporary session folder that holds `game_root`.
pub fn remove_demo_session(game_root: &Path) {
    let Some(session) = game_root.parent() else {
        return;
    };
    let is_session = session
        .file_name()
        .map(|n| n.to_string_lossy().starts_with(DEMO_DIR_PREFIX))
        .unwrap_or(false);
    if is_session {
        let _ = std::fs::remove_dir_all(session);
        if let Some(parent) = session.parent() {
            if parent
                .file_name()
                .map(|n| n == "demo-sessions")
                .unwrap_or(false)
            {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
}

/// Locate the session directory and owner pid from a demo project/game path.
pub fn demo_session_info(path: &str) -> Option<(PathBuf, u32)> {
    let p = Path::new(path);
    for ancestor in p.ancestors() {
        let Some(name) = ancestor.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(DEMO_DIR_PREFIX) else {
            continue;
        };
        let Some(pid) = rest.split('-').next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        return Some((ancestor.to_path_buf(), pid));
    }
    None
}

/// True when a process with `pid` is still alive (Linux `/proc` check).
pub fn demo_pid_live(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// True for paths belonging to the temporary demo sessions or the legacy
/// persistent `~/.config/Mima/demo-game` fixture.
pub fn is_demo_artifact_path(path: &str) -> bool {
    let p = Path::new(path);
    if p.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .starts_with(DEMO_DIR_PREFIX)
    }) {
        return true;
    }
    crate::config_dir()
        .map(|cfg| p.starts_with(cfg.join("demo-game")))
        .unwrap_or(false)
}

/// Remove leftover demo files from older builds and crashed demo sessions.
/// Safe to call on every Mima startup; currently live demo sessions are kept.
pub fn cleanup_stale_demo_artifacts() {
    let current = std::process::id();
    if let Some(cfg) = crate::config_dir() {
        let legacy = cfg.join("demo-game");
        if legacy.is_dir() {
            let _ = std::fs::remove_dir_all(legacy);
        }
        let sessions = cfg.join("demo-sessions");
        clean_session_entries(&sessions, current);
        let _ = std::fs::remove_dir(&sessions);
    }

    // Older builds put sessions directly under temp_dir, which under Nix is
    // a per-invocation `/tmp/nix-shell.XXXXXX`. Check all known spots so a
    // demo started in one terminal is cleaned by Mima started in another.
    let temp = std::env::temp_dir();
    clean_session_entries(&temp, current);
    let tmp = Path::new("/tmp");
    if temp != tmp {
        clean_session_entries(tmp, current);
        if let Ok(entries) = std::fs::read_dir(tmp) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with("nix-shell.") {
                    continue;
                }
                let path = entry.path();
                if path.is_dir() {
                    clean_session_entries(&path, current);
                }
            }
        }
    }
}

fn clean_session_entries(dir: &Path, current_pid: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix(DEMO_DIR_PREFIX) else {
            continue;
        };
        let Some(pid) = rest.split('-').next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == current_pid || demo_pid_live(pid) {
            continue;
        }
        let _ = std::fs::remove_dir_all(entry.path());
    }
}

/// Write the built-in demo game under `dir`. Missing files are created;
/// existing files are left alone so applied translations and user edits are
/// preserved.
pub fn write_demo_game(dir: &Path) -> Result<()> {
    for (rel, value) in demo_json_files() {
        let path = dir.join(rel);
        if path.is_file() {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let mut bytes = serde_json::to_vec_pretty(&value)?;
        bytes.push(b'\n');
        std::fs::write(&path, bytes)
            .with_context(|| format!("write demo file {}", path.display()))?;
    }

    write_if_missing(
        dir,
        "www/js/rpg_core.js",
        b"// Mima demo game stub. Only the data files are used for translation tests.\n",
    )?;

    let plugins = json!([
        {
            "name": "MimaDemoWindow",
            "status": true,
            "description": "Demo plugin parameters for translation testing.",
            "parameters": {
                "WindowTitle": "冒険者手帳",
                "Choices": "[\"冒険を続ける\",\"宿屋で休む\"]"
            }
        }
    ]);
    let plugins_js = format!(
        "// Mima demo plugin parameters.\nvar $plugins = {};\n",
        serde_json::to_string(&plugins)?
    );
    write_if_missing(dir, "www/js/plugins.js", plugins_js.as_bytes())?;

    write_if_missing(
        dir,
        "www/index.html",
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Mima Demo Game</title></head>\n<body><p>Mima Demo Game — RPG Maker MV data fixture.</p></body></html>\n"
            .as_bytes(),
    )?;

    write_if_missing(
        dir,
        "www/bookshelf/冒険者の手帳.txt",
        "冒険者の心得\n\
         その一、相手の出方を見てから動け。\n\
         その二、宿代はきちんと払え。\n\
         その三、肉まんは分けて食べるとうまい。\n"
            .as_bytes(),
    )?;

    write_if_missing(dir, "www/img/pictures/demo_menu.png", DEMO_IMAGE)?;
    Ok(())
}

fn write_if_missing(dir: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(rel);
    if path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(&path, bytes).with_context(|| format!("write demo file {}", path.display()))
}

