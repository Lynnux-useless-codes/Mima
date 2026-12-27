/// Collect translatable strings from plugin parameters in `js/plugins.js`.
fn collect_plugin_params(
    root: &Path,
    backup_dir: Option<&Path>,
    strings: &mut Vec<GameString>,
) {
    let resources = resource_stems(root);
    let path = original_root_path(root, backup_dir, "js/plugins.js");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Some(start) = text.find('[') else { return };
    let Some(end) = text.rfind(']') else { return };
    let Ok(array) = serde_json::from_str::<Value>(&text[start..=end]) else {
        return;
    };
    let Some(plugins) = array.as_array() else { return };

    fn harvest(
        pi: usize,
        param: &str,
        pointer: &str,
        text: &str,
        resources: &HashSet<String>,
        out: &mut Vec<GameString>,
    ) {
        if !has_cjk(text)
            || looks_like_path(text)
            || text.chars().count() > 500
            || text.trim().is_empty()
        {
            return;
        }
        // A value matching a real image/audio filename is a resource name,
        // never prose — even if the field name did not give it away.
        if resources.contains(&text.trim().to_lowercase()) {
            return;
        }
        // Also reject known resource fields anywhere in the pointer.
        if pointer.split('/').any(|seg| {
            let seg = seg.strip_prefix('~').unwrap_or(seg);
            is_resource_param_field(seg)
        }) {
            return;
        }
        let key = if pointer.is_empty() {
            format!("js/plugins.js#p{pi}/{param}")
        } else {
            format!("js/plugins.js#p{pi}/{param}{pointer}")
        };
        let keep = crate::guard::rpgm_keep_tokens(&key, text);
        out.push(GameString {
            key,
            source: text.to_string(),
            translation: None,
            origin: Origin::None,
            keep,
            problems: Vec::new(),
            speaker: None,
        });
    }

    fn walk(
        pi: usize,
        param: &str,
        value: &Value,
        pointer: &mut String,
        depth: usize,
        resources: &HashSet<String>,
        out: &mut Vec<GameString>,
    ) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    if is_resource_param_field(k) {
                        continue;
                    }
                    let len = pointer.len();
                    pointer.push('/');
                    for c in k.chars() {
                        match c {
                            '~' => pointer.push_str("~0"),
                            '/' => pointer.push_str("~1"),
                            c => pointer.push(c),
                        }
                    }
                    walk(pi, param, v, pointer, depth, resources, out);
                    pointer.truncate(len);
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    let len = pointer.len();
                    pointer.push('/');
                    pointer.push_str(&i.to_string());
                    walk(pi, param, v, pointer, depth, resources, out);
                    pointer.truncate(len);
                }
            }
            Value::String(t) => {
                let trimmed = t.trim_start();
                // Some plugin parameters store JSON inside JSON strings.
                if depth < 6
                    && t.len() <= 200_000
                    && (trimmed.starts_with('{') || trimmed.starts_with('['))
                {
                    if let Ok(nested) = serde_json::from_str::<Value>(t) {
                        walk(pi, param, &nested, pointer, depth + 1, resources, out);
                        return;
                    }
                }
                harvest(pi, param, pointer, t, resources, out);
            }
            _ => {}
        }
    }

    for (pi, plugin) in plugins.iter().enumerate() {
        let Some(params) = plugin.get("parameters").and_then(|p| p.as_object()) else {
            continue;
        };
        for (param, value) in params {
            let Some(raw) = value.as_str() else { continue };
            match serde_json::from_str::<Value>(raw) {
                Ok(nested) => {
                    let mut pointer = String::new();
                    walk(pi, param, &nested, &mut pointer, 0, &resources, strings);
                }
                Err(_) => harvest(pi, param, "", raw, &resources, strings),
            }
        }
    }
}

/// Recursively collect `.js` files below `js/plugins`, returning paths
/// relative to that folder with `/` separators so plugin loaders that keep
/// subfolders (e.g. `option/GameOptions.js`) are covered too.
fn collect_plugin_js_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file()
                && path.extension().map(|x| x == "js").unwrap_or(false)
            {
                if let Ok(rel) = path.strip_prefix(dir) {
                    files.push((
                        rel.to_string_lossy().replace('\\', "/"),
                        path,
                    ));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// Collect Japanese string literals from `js/plugins/**/*.js` files.
/// Keys are `js/plugins/<relative-file>#<byte-offset>` so applying can reopen
/// the exact literal. Comments and regex text are skipped; template literals
/// are included with their `${...}` expressions preserved as keep tokens.
fn collect_plugin_literals(
    root: &Path,
    backup_dir: Option<&Path>,
    strings: &mut Vec<GameString>,
) {
    let dir = root.join("js").join("plugins");
    if !dir.is_dir() {
        return;
    }
    for (rel, _path) in collect_plugin_js_files(&dir) {
        let source_path =
            original_root_path(root, backup_dir, &format!("js/plugins/{rel}"));
        let Ok(text) = std::fs::read_to_string(&source_path) else {
            continue;
        };
        for literal in crate::jsstr::literals(&text) {
            let value = literal.value;
            if !has_cjk(&value) || looks_like_path(&value) || value.trim().is_empty() {
                continue;
            }
            push_string(
                strings,
                format!("js/plugins/{rel}#{}", literal.offset),
                value.clone(),
            );
        }
    }
}

fn push_string(strings: &mut Vec<GameString>, key: String, source: String) {
    if source.trim().is_empty() {
        return;
    }
    // skip pure numeric / single-char strings
    if source.len() < 2 {
        return;
    }
    let keep = crate::guard::rpgm_keep_tokens(&key, &source);
    strings.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep,
        problems: Vec::new(),
        speaker: None,
    });
}

fn extract_map(fname: &str, json: &Value, strings: &mut Vec<GameString>) {
    let events = match json.get("events").and_then(|v| v.as_array()) {
        Some(e) => e,
        None => return,
    };

    // Display name
    if let Some(name) = json.get("displayName").and_then(|v| v.as_str()) {
        if !name.is_empty() {
            push_string(strings, format!("{fname}#displayName"), name.to_string());
        }
    }

    for ev in events.iter().filter(|e| !e.is_null()) {
        let ev_id = ev.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        if let Some(note) = ev.get("note").and_then(Value::as_str) {
            push_name_pop_tags(
                strings,
                &format!("{fname}#e{ev_id}/namePop"),
                note,
            );
        }
        let pages = match ev.get("pages").and_then(|v| v.as_array()) {
            Some(p) => p,
            None => continue,
        };

        for (pi, page) in pages.iter().enumerate() {
            let list = match page.get("list").and_then(|v| v.as_array()) {
                Some(l) => l,
                None => continue,
            };

            let mut text_buf: Vec<String> = Vec::new();
            let mut text_start = 0usize;

            for (ci, cmd) in list.iter().enumerate() {
                let code = cmd.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
                let params = cmd.get("parameters").and_then(|v| v.as_array());

                match code {
                    401 => {
                        // dialogue line — accumulate
                        if text_buf.is_empty() {
                            text_start = ci;
                        }
                        if let Some(p) = params {
                            if let Some(text) = p.first().and_then(|v| v.as_str()) {
                                text_buf.push(text.to_string());
                            }
                        }
                    }
                    402 => {
                        // flush any accumulated dialogue first
                        flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
                        // choice option
                        if let Some(text) = choice_text(list, ci, cmd) {
                            push_string(
                                strings,
                                format!("{fname}#e{ev_id}/p{pi}/c{ci}"),
                                text,
                            );
                        }
                    }
                    _ => {
                        flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
                        extract_command_extras(strings, fname, ev_id, pi, ci, cmd);
                    }
                }
            }
            flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
        }
    }
}

/// Text of one 402 choice branch. Prefer parameter 1 (editor copy); fall
/// back to the choices array of the nearest preceding 102 command.
fn choice_text(list: &[Value], ci: usize, cmd: &Value) -> Option<String> {
    let params = cmd.get("parameters").and_then(Value::as_array)?;
    if let Some(text) = params.get(1).and_then(Value::as_str) {
        if !text.trim().is_empty() {
            return Some(text.to_string());
        }
    }
    let index = params.first().and_then(Value::as_u64)? as usize;
    let show = list[..ci]
        .iter()
        .rev()
        .filter(|c| c.get("code").and_then(Value::as_i64) == Some(102))
        .find(|c| same_indent(c, cmd))
        .or_else(|| {
            list[..ci]
                .iter()
                .rev()
                .find(|c| c.get("code").and_then(Value::as_i64) == Some(102))
        })?;
    let choices = show.get("parameters")?.as_array()?.first()?.as_array()?;
    let text = choices.get(index)?.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// Commands at the same indent belong to the same branch level.
fn same_indent(candidate: &Value, cmd: &Value) -> bool {
    match (
        candidate.get("indent").and_then(Value::as_i64),
        cmd.get("indent").and_then(Value::as_i64),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn flush_dialogue(
    strings: &mut Vec<GameString>,
    fname: &str,
    ev_id: u64,
    pi: usize,
    start: usize,
    buf: &mut Vec<String>,
) {
    if buf.is_empty() {
        return;
    }
    let joined = buf.join("\n");
    push_string(strings, format!("{fname}#e{ev_id}/p{pi}/i{start}"), joined);
    buf.clear();
}

