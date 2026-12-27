fn add_known_field_skips(fname: &str, json: &Value, skips: &mut Vec<String>) {
    match fname {
        "Actors.json" => add_record_skips(json, &["name", "nickname", "profile"], skips),
        "Classes.json" | "Items.json" | "Skills.json" | "Weapons.json"
        | "Armors.json" => add_record_skips(
            json,
            &["name", "description", "message1", "message2", "message3", "message4"],
            skips,
        ),
        "States.json" => add_record_skips(
            json,
            &["name", "message1", "message2", "message3", "message4"],
            skips,
        ),
        "Enemies.json" => add_record_skips(json, &["name"], skips),
        "System.json" => {
            for field in [
                "gameTitle",
                "elements",
                "skillTypes",
                "weaponTypes",
                "armorTypes",
                "equipTypes",
                "terms",
                // Editor-only labels.
                "switches",
                "variables",
            ] {
                skips.push(format!("/{field}"));
            }
        }
        f if f.starts_with("Map") && f.ends_with(".json") => {
            skips.push("/displayName".into());
        }
        _ => {}
    }
}

/// Collect `bookshelf/**.txt` line by line (library / lore books).
fn collect_bookshelf(
    root: &Path,
    backup_dir: Option<&Path>,
    strings: &mut Vec<GameString>,
) {
    let shelf = root.join("bookshelf");
    if !shelf.is_dir() {
        return;
    }
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(root, &path, files);
            } else if path
                .extension()
                .map(|x| x == "txt" || x == "md")
                .unwrap_or(false)
            {
                files.push(path);
            }
        }
    }

    let mut files = Vec::new();
    walk(root, &shelf, &mut files);
    files.sort();

    for path in files {
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let source_path = original_root_path(root, backup_dir, &rel);
        let Ok(text) = std::fs::read_to_string(&source_path) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || !has_cjk(trimmed) {
                continue;
            }
            push_string(
                strings,
                format!("{rel}#L{i}"),
                line.to_string(),
            );
        }
    }
}

/// Escape one key segment for the `~`-separated plugin-arg key format.
fn escape_segment(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

/// Walk a plugin-command argument value, pushing translatable strings.
/// Nested JSON stored inside a string argument is walked recursively.
fn collect_arg_value(
    prefix: &str,
    value: &Value,
    depth: usize,
    out: &mut Vec<GameString>,
) {
    match value {
        Value::String(text) => {
            let trimmed = text.trim_start();
            if depth < 6
                && text.len() <= 200_000
                && (trimmed.starts_with('{') || trimmed.starts_with('['))
            {
                if let Ok(nested) = serde_json::from_str::<Value>(text) {
                    collect_arg_value(prefix, &nested, depth + 1, out);
                    return;
                }
            }
            if has_cjk(text) && !looks_like_path(text) && !text.trim().is_empty() {
                push_string(out, prefix.to_string(), text.clone());
            }
        }
        Value::Object(map) => {
            for (key, v) in map {
                let p = format!("{prefix}~{}", escape_segment(key));
                collect_arg_value(&p, v, depth + 1, out);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                let p = format!("{prefix}~{i}");
                collect_arg_value(&p, v, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// Speakername + plugin-command arguments for one command.
fn extract_command_extras(
    strings: &mut Vec<GameString>,
    fname: &str,
    ev_id: u64,
    page: usize,
    ci: usize,
    cmd: &Value,
) {
    let Some(params) = cmd.get("parameters").and_then(|v| v.as_array()) else {
        return;
    };
    let code = cmd.get("code").and_then(|v| v.as_i64()).unwrap_or(0);

    // MZ show-text: parameters[4] is the speaker name shown in the window.
    if code == 101 {
        if let Some(name) = params.get(4).and_then(|v| v.as_str()) {
            if has_cjk(name) && !name.trim().is_empty() {
                push_string(
                    strings,
                    format!("{fname}#e{ev_id}/p{page}/n{ci}"),
                    name.to_string(),
                );
            }
        }
    }

    // Annotation commands can carry the same runtime tag as an event note.
    if code == 108 {
        if let Some(text) = params.first().and_then(Value::as_str) {
            push_name_pop_tags(
                strings,
                &format!("{fname}#e{ev_id}/p{page}/t{ci}/namePop"),
                text,
            );
        }
    }

    // MZ plugin command: parameters[3] is an object of string arguments.
    if code == 357 {
        if let Some(args) = params.get(3).and_then(|v| v.as_object()) {
            for (key, value) in args {
                let prefix = format!(
                    "{fname}#e{ev_id}/p{page}/a{ci}~{}",
                    escape_segment(key)
                );
                collect_arg_value(&prefix, value, 0, strings);
            }
        }
    }
}

/// Reject parameter values that look like resource paths or code, not prose.
fn looks_like_path(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    const MARKERS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".webp", ".ogg", ".m4a", ".wav", ".mp3",
        ".json", ".js", ".wav", "img/", "audio/", "pictures/", "facesets/",
        "characters/", "sv_actors/", "tilesets/", "animations/", "http://",
        "https://",
    ];
    let lower = t.to_lowercase();
    MARKERS.iter().any(|m| lower.contains(m))
}

/// Plugin struct fields that hold resource filenames, not display text.
/// Translating these makes plugins request `img/...` or `audio/...` files
/// that do not exist, so they must never be extracted or written back.
pub(crate) fn is_resource_param_field(field: &str) -> bool {
    let lower = field.to_lowercase();
    matches!(
        lower.as_str(),
        "imagename"
            | "filename"
            | "picturename"
            | "charactername"
            | "facename"
            | "battlername"
            | "parallaxname"
            | "tilesetname"
            | "animationname"
            | "animation1name"
            | "animation2name"
            | "bgmname"
            | "bgsname"
            | "sename"
            | "mename"
            | "moviename"
            | "videoname"
            | "assetname"
            | "splashname"
    )
}

/// Filenames (without extension) of real image/audio resources. Used to
/// reject plugin parameter values that are resource names even when the
/// field is not in the list above.
fn resource_stems(root: &Path) -> HashSet<String> {
    let mut stems = HashSet::new();
    for dir in ["img", "audio", "www/img", "www/audio"] {
        let dir = root.join(dir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut stack: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    stack.extend(entries.flatten().map(|e| e.path()));
                }
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                // XLibrary sometimes renames `.png` to `.png_`; strip both.
                let stem = stem.strip_suffix('_').unwrap_or(stem);
                if !stem.trim().is_empty() {
                    stems.insert(stem.to_lowercase());
                }
            }
        }
    }
    stems
}

