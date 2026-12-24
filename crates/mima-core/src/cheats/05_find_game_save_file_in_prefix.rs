/// Find the game's most likely save file inside a Wine/Proton prefix. Matches
/// product/folder/executable (and Unity `app.info`) names against AppData,
/// Documents, Saved Games and ProgramData paths, then prefers save-like files
/// over config/state/log files. Used when a Windows game stores saves outside
/// its install folder (e.g. `AppData/LocalLow/<Company>/<Game>`).
pub fn find_game_save_file_in_prefix(game_root: &Path, prefix: &Path) -> Option<PathBuf> {
    if !game_root.is_dir() || !prefix.is_dir() {
        return None;
    }
    let prefix_root = if prefix.join("drive_c").is_dir() {
        prefix.to_path_buf()
    } else if prefix.join("pfx").join("drive_c").is_dir() {
        prefix.join("pfx")
    } else {
        return None;
    };
    let (strong, company) = collect_game_save_tokens(game_root);
    if strong.is_empty() {
        return None;
    }
    let mut found: Vec<PrefixSaveCandidate> = Vec::new();
    let users_dir = prefix_root.join("drive_c").join("users");
    if let Ok(users) = std::fs::read_dir(&users_dir) {
        for user in users.flatten() {
            let Ok(file_type) = user.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let user_root = user.path();
            for sub in [
                "AppData/LocalLow",
                "AppData/Roaming",
                "AppData/Local",
                "Documents",
                "My Documents",
                "Saved Games",
            ] {
                let base = user_root.join(sub);
                if base.is_dir() {
                    walk_prefix_save_dir(
                        &base,
                        0,
                        7,
                        0,
                        false,
                        &strong,
                        &company,
                        &mut found,
                    );
                }
            }
        }
    }
    let program_data = prefix_root.join("drive_c").join("ProgramData");
    if program_data.is_dir() {
        walk_prefix_save_dir(
            &program_data,
            0,
            6,
            0,
            false,
            &strong,
            &company,
            &mut found,
        );
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.mtime.cmp(&a.mtime))
            .then_with(|| a.path.cmp(&b.path))
    });
    found.dedup_by(|a, b| a.path == b.path);
    found.into_iter().next().map(|candidate| candidate.path)
}

fn collect_save_candidates(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 2 || out.len() >= 200 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') || name == "cache" || name == "backup" {
                continue;
            }
            collect_save_candidates(&path, depth + 1, out);
        } else if ft.is_file() && is_save_candidate(&path) {
            out.push(path);
        }
    }
}

fn is_es3_text_candidate(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut head = [0u8; 8192];
    let Ok(n) = file.read(&mut head) else {
        return false;
    };
    let text = String::from_utf8_lossy(&head[..n]);
    crate::es3_save::looks_like_es3_bytes(text.as_bytes())
}

fn is_save_candidate(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "persistent" {
        return true;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "json" | "sav" | "es3" | "ksd" | "kdt" | "rpgsave" | "rmmzsave" | "save" | "hi" | "cfg"
    ) {
        return true;
    }
    let is_script = ext.len() == 3
        && ext.starts_with('s')
        && ext[1..].bytes().all(|b| b.is_ascii_digit());
    if is_script {
        return true;
    }
    if ext == "txt" || ext.is_empty() {
        return is_es3_text_candidate(path);
    }
    false
}

fn is_root_save_candidate(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "es3" | "sav" | "rpgsave" | "rmmzsave" | "ksd" | "kdt" | "save"
    ) {
        return true;
    }
    if ext == "txt" || ext.is_empty() {
        return is_es3_text_candidate(path);
    }
    false
}

