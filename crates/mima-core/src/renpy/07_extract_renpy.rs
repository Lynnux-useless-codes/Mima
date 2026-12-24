/// Extract Ren'Py dialogue, menu captions, and `_()` UI strings.
pub fn extract_renpy(root: &Path) -> Result<StringTable> {
    let game_dir = root.join("game");
    if !game_dir.is_dir() {
        bail!("no game/ folder found at {}", game_dir.display());
    }
    let mut ctx = ExtractCtx {
        strings: Vec::new(),
        seen_keys: HashSet::new(),
        seen_ui: HashSet::new(),
        fallback_file: "renpy/script.rpy".into(),
    };

    let mut archive_paths: Vec<PathBuf> = std::fs::read_dir(&game_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|x| x.eq_ignore_ascii_case("rpa"))
                    .unwrap_or(false)
        })
        .collect();
    archive_paths.sort();

    let mut any_script = false;
    for archive_path in &archive_paths {
        let Ok(index) = parse_rpa(archive_path) else {
            continue;
        };
        let mut names: Vec<String> = index
            .entries
            .keys()
            .filter(|name| is_game_script_entry(name))
            .cloned()
            .collect();
        names.sort();
        for name in names {
            let Some(chunks) = index.entries.get(&name) else {
                continue;
            };
            let Ok(bytes) = read_rpa_entry(archive_path, chunks) else {
                continue;
            };
            any_script = true;
            extract_from_rpyc(&bytes, &name, &mut ctx);
        }

        let mut data_names: Vec<String> = index
            .entries
            .keys()
            .filter(|name| is_game_data_entry(name))
            .cloned()
            .collect();
        data_names.sort();
        for name in data_names {
            let Some(chunks) = index.entries.get(&name) else {
                continue;
            };
            let Ok(bytes) = read_rpa_entry(archive_path, chunks) else {
                continue;
            };
            // Keep extraction bounded for unexpectedly huge data files.
            if bytes.len() > 16 * 1024 * 1024 {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let mut found = Vec::new();
            extract_data_strings(text, &name, &mut found);
            for item in found {
                ctx.add_ui_string(&item);
            }
        }
    }

    let mut loose = Vec::new();
    loose_rpyc_files(&game_dir, &mut loose);
    loose.sort();
    // Prefer loose scripts over archive duplicates by processing them first
    // would be nicer, but seen_keys already de-dupes identical identifiers.
    for path in loose {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        any_script = true;
        extract_from_rpyc(&bytes, &rel, &mut ctx);
    }

    let mut data_files = Vec::new();
    collect_data_files(&game_dir, &mut data_files);
    data_files.sort();
    for path in data_files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let mut found = Vec::new();
        extract_data_strings(text, &rel, &mut found);
        for item in found {
            ctx.add_ui_string(&item);
        }
    }

    if !any_script {
        bail!(
            "no Ren'Py compiled scripts (*.rpyc) found in {}",
            game_dir.display()
        );
    }

    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "Ren'Py".into(),
        language: "ja".into(),
        encryption: None,
        strings: ctx.strings,
    })
}

// ─── Apply ───────────────────────────────────────────────────────────────

fn quote_renpy(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x07' => out.push_str("\\a"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\x0b' => out.push_str("\\v"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn load_sources_for_apply(backup_dir: &Path) -> HashMap<String, String> {
    let path = backup_dir
        .parent()
        .map(|p| p.join("strings.jsonl"))
        .unwrap_or_default();
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(key) = value.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(source) = value.get("source").and_then(|v| v.as_str()) else {
            continue;
        };
        out.insert(key.to_string(), source.to_string());
    }
    out
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

