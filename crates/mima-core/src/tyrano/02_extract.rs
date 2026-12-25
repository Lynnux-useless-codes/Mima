/// Extract translatable TyranoScript strings from every `.ks` scenario in
/// `resources/app.asar` (or a loose `data/scenario` tree).
pub fn extract_tyrano(root: &Path) -> Result<StringTable> {
    let mut strings = Vec::new();
    let mut seen = HashSet::new();
    let mut found_script = false;

    if let Some(archive) = find_tyrano_asar(root) {
        if let Ok(info) = read_asar_info(&archive) {
            let archive_rel = archive
                .strip_prefix(root)
                .unwrap_or(&archive)
                .to_string_lossy()
                .replace('\\', "/");
            let mut entries: Vec<AsarFile> = list_asar_files(&info.header)
                .into_iter()
                .filter(|f| is_scenario_ks(&f.path))
                .collect();
            entries.sort_by(|a, b| a.path.cmp(&b.path));
            for entry in entries {
                if entry.unpacked || entry.size > 4 * 1024 * 1024 {
                    continue;
                }
                let Ok(bytes) = read_asar_entry(&archive, info.data_base, &entry) else {
                    continue;
                };
                let (text, _, _) = crate::kirikiri::decode_script(&bytes);
                found_script = true;
                let label = format!("{archive_rel}/{}", entry.path);
                extract_tyrano_ks(&label, &text, &mut strings, &mut seen);
            }
            if let Some(entry) = list_asar_files(&info.header)
                .into_iter()
                .find(|f| f.path.eq_ignore_ascii_case("tyrano/lang.js"))
            {
                if !entry.unpacked && entry.size <= 4 * 1024 * 1024 {
                    if let Ok(bytes) = read_asar_entry(&archive, info.data_base, &entry)
                    {
                        let (text, _, _) = crate::kirikiri::decode_script(&bytes);
                        let label = format!("{archive_rel}/{}", entry.path);
                        extract_tyrano_lang(&label, &text, &mut strings, &mut seen);
                    }
                }
            }
        }
    }

    if let Some((base, prefix)) = find_tyrano_loose(root) {
        let scenario = base.join("data").join("scenario");
        let mut files = Vec::new();
        collect_ks_files(&scenario, &mut files);
        files.sort();
        for path in files {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let (text, _, _) = crate::kirikiri::decode_script(&bytes);
            found_script = true;
            let rel = path
                .strip_prefix(&base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let label = format!("{prefix}{rel}");
            extract_tyrano_ks(&label, &text, &mut strings, &mut seen);
        }
        let lang_path = base.join("tyrano").join("lang.js");
        if let Ok(bytes) = std::fs::read(&lang_path) {
            let (text, _, _) = crate::kirikiri::decode_script(&bytes);
            let label = format!("{prefix}tyrano/lang.js");
            extract_tyrano_lang(&label, &text, &mut strings, &mut seen);
        }
    }

    if !found_script {
        bail!(
            "no TyranoScript scenario files found under {} (looked for resources/app.asar or loose data/scenario/*.ks)",
            root.display()
        );
    }

    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "TyranoScript".into(),
        language: "ja".into(),
        encryption: None,
        strings,
    })
}

fn is_scenario_ks(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("data/scenario/") && lower.ends_with(".ks")
}

fn collect_ks_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect_ks_files(&path, out);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ks"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn push_tyrano_string(
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
    key: String,
    source: String,
) {
    if source.trim().is_empty() || source.len() < 2 || !seen.insert(key.clone()) {
        return;
    }
    let keep = crate::kirikiri::keep_tokens(&source);
    out.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep,
        problems: Vec::new(),
    });
}

fn extractable_text(value: &str) -> bool {
    crate::kirikiri::has_japanese_letters(value)
        && !value.trim().is_empty()
        && value.chars().count() <= 2000
        && !looks_like_resource_path(value)
}

fn looks_like_resource_path(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.starts_with("./") || trimmed.starts_with("../") || trimmed.starts_with('/') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    [
        ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ogg", ".mp3", ".wav",
        ".mp4", ".webm", ".ks", ".js", ".css", ".html", ".ttf", ".otf", ".woff",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn extract_tyrano_ks(
    label: &str,
    text: &str,
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
) {
    let mut in_script = false;
    let marker = text
        .split('\n')
        .position(|l| is_mima_lang_set_line(l.strip_suffix('\r').unwrap_or(l)));
    for (raw_idx, piece) in text.split('\n').enumerate() {
        if Some(raw_idx) == marker {
            continue;
        }
        let line_idx = raw_idx - usize::from(marker.is_some_and(|m| raw_idx > m));
        let line = piece.strip_suffix('\r').unwrap_or(piece);
        let trimmed = line.trim_start();
        if !in_script {
            if crate::kirikiri::is_script_boundary(trimmed, "iscript") {
                in_script = true;
                continue;
            }
        } else {
            if crate::kirikiri::is_script_boundary(trimmed, "endscript") {
                in_script = false;
                continue;
            }
            extract_tyrano_js_line(label, line_idx, line, out, seen);
            continue;
        }
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('*')
            || trimmed.starts_with('#')
            || trimmed.starts_with("//")
        {
            continue;
        }
        extract_tyrano_tag_text(label, line_idx, line, out, seen);
        if trimmed.starts_with('@') {
            continue;
        }
        let Some(start) = crate::kirikiri::message_start(line) else {
            continue;
        };
        let suffix = &line[start..];
        let source = crate::kirikiri::expand_ruby_c(suffix);
        if crate::kirikiri::has_visible_japanese(&source) {
            push_tyrano_string(
                out,
                seen,
                format!("{label}#L{line_idx}"),
                source,
            );
        }
    }
}

fn tag_name(tag: &str) -> &str {
    tag.strip_prefix('[')
        .unwrap_or(tag)
        .split(|c: char| c.is_whitespace() || c == ']')
        .next()
        .unwrap_or("")
}

fn extract_tyrano_tag_text(
    label: &str,
    line_idx: usize,
    line: &str,
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
) {
    let mut tag_ordinal = 0usize;
    let mut text_ordinal = 0usize;
    let mut jname_ordinal = 0usize;
    let mut val_ordinal = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                let name = tag_name(tag).to_string();
                let attrs = crate::kirikiri::parse_tag_attrs(tag);
                if name == "eval" || name == "tb_eval" {
                    if let Some(exp) = attrs
                        .iter()
                        .find(|a| a.name == "exp" && a.literal)
                    {
                        for (lit_idx, lit) in
                            crate::kirikiri::scan_tjs_literals(&exp.value).into_iter().enumerate()
                        {
                            if !extractable_text(&lit.value) {
                                continue;
                            }
                            let value = lit
                                .value
                                .replace("\r\n", " ")
                                .replace('\n', " ")
                                .replace('\r', " ");
                            push_tyrano_string(
                                out,
                                seen,
                                format!("{label}#L{line_idx}:expr:{tag_ordinal}:{lit_idx}"),
                                value,
                            );
                        }
                    }
                }
                for attr in attrs {
                    if !attr.literal {
                        continue;
                    }
                    match attr.name.as_str() {
                        "text" => {
                            let ord = text_ordinal;
                            text_ordinal += 1;
                            if extractable_text(&attr.value) {
                                let value = attr
                                    .value
                                    .replace("\r\n", " ")
                                    .replace('\n', " ")
                                    .replace('\r', " ");
                                push_tyrano_string(
                                    out,
                                    seen,
                                    format!("{label}#L{line_idx}:text:{ord}"),
                                    value,
                                );
                            }
                        }
                        "jname" => {
                            let ord = jname_ordinal;
                            jname_ordinal += 1;
                            if extractable_text(&attr.value) {
                                let value = attr
                                    .value
                                    .replace("\r\n", " ")
                                    .replace('\n', " ")
                                    .replace('\r', " ");
                                push_tyrano_string(
                                    out,
                                    seen,
                                    format!("{label}#L{line_idx}:jname:{ord}"),
                                    value,
                                );
                            }
                        }
                        "val" => {
                            let ord = val_ordinal;
                            val_ordinal += 1;
                            if name == "tb_eval" && extractable_text(&attr.value) {
                                let value = attr
                                    .value
                                    .replace("\r\n", " ")
                                    .replace('\n', " ")
                                    .replace('\r', " ");
                                push_tyrano_string(
                                    out,
                                    seen,
                                    format!("{label}#L{line_idx}:val:{ord}"),
                                    value,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                tag_ordinal += 1;
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
}

fn strip_js_line_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        let len = ch.len_utf8();
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
        } else if ch == '/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
        i += len;
    }
    line
}

fn extract_tyrano_js_line(
    label: &str,
    line_idx: usize,
    line: &str,
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.contains("console.")
        || trimmed.starts_with("throw ")
    {
        return;
    }
    let code = strip_js_line_comment(line);
    for (lit_idx, lit) in crate::kirikiri::scan_tjs_literals(code).into_iter().enumerate() {
        if !extractable_text(&lit.value) {
            continue;
        }
        let value = lit
            .value
            .replace("\r\n", " ")
            .replace('\n', " ")
            .replace('\r', " ");
        push_tyrano_string(
            out,
            seen,
            format!("{label}#L{line_idx}:js:{lit_idx}"),
            value,
        );
    }
}
