/// Exact `[...]` control tags in a KAG message string, used as guard keep
/// tokens so translation cannot drop tags like `[pcms]`, `[r]`, `[emb ...]`.
pub fn keep_tokens(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < source.len() {
        let ch = source[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(source, pos) {
                out.push(source[pos..end].to_string());
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    out
}

fn make_keep(source: &str) -> Vec<String> {
    keep_tokens(source)
}

fn push_string(strings: &mut Vec<GameString>, key: String, source: String) {
    if source.trim().is_empty() || source.len() < 2 {
        return;
    }
    let keep = make_keep(&source);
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

/// Extract message lines and literal `text=` UI attributes from one `.ks`.
fn extract_ks_text(label: &str, text: &str, out: &mut Vec<GameString>) {
    let mut in_script = false;
    for (line_idx, piece) in text.split('\n').enumerate() {
        let line = piece.strip_suffix('\r').unwrap_or(piece);
        let trimmed = line.trim_start();
        if !in_script {
            if is_script_boundary(trimmed, "iscript") {
                in_script = true;
                continue;
            }
        } else {
            if is_script_boundary(trimmed, "endscript") {
                in_script = false;
            }
            continue;
        }
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('*')
            || trimmed.starts_with("//")
        {
            continue;
        }
        if trimmed.starts_with('@') {
            // Single-line KAG command; no display text on these in the game,
            // but still harvest text attributes if any.
            extract_text_attrs(label, line_idx, line, out);
            continue;
        }

        // Harvest literal `text=` attributes from all tags on the line.
        extract_text_attrs(label, line_idx, line, out);

        let Some(start) = message_start(line) else {
            continue;
        };
        let suffix = &line[start..];
        let source = expand_ruby_c(suffix);
        if !has_visible_japanese(&source) {
            continue;
        }
        push_string(out, format!("{label}#L{line_idx}"), source);
    }
}

/// One quoted string literal inside a TJS expression.
#[derive(Debug, Clone)]
pub(crate) struct TjsLiteral {
    pub(crate) start: usize,
    pub(crate) content_start: usize,
    pub(crate) content_end: usize,
    pub(crate) quote: char,
    pub(crate) value: String,
}

pub(crate) fn scan_tjs_literals(s: &str) -> Vec<TjsLiteral> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < s.len() {
        let ch = s[pos..].chars().next().unwrap();
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = pos;
            let content_start = pos + 1;
            let mut scan = content_start;
            let mut value = String::new();
            let mut closed = false;
            while scan < s.len() {
                let c = s[scan..].chars().next().unwrap();
                if c == '\\' {
                    scan += 1;
                    if scan < s.len() {
                        let next = s[scan..].chars().next().unwrap();
                        match next {
                            'n' => value.push('\n'),
                            'r' => value.push('\r'),
                            't' => value.push('\t'),
                            other => value.push(other),
                        }
                        scan += next.len_utf8();
                    }
                    continue;
                }
                if c == quote {
                    let content_end = scan;
                    scan += c.len_utf8();
                    out.push(TjsLiteral {
                        start,
                        content_start,
                        content_end,
                        quote,
                        value,
                    });
                    pos = scan;
                    closed = true;
                    break;
                }
                value.push(c);
                scan += c.len_utf8();
            }
            if closed {
                continue;
            }
            break;
        }
        pos += ch.len_utf8();
    }
    out
}

fn eval_lhs(exp: &str, lit_start: usize) -> Option<String> {
    let before = exp[..lit_start].trim_end();
    let without_eq = before.strip_suffix('=')?;
    if without_eq.ends_with(['=', '!', '<', '>']) {
        return None;
    }
    let lhs = without_eq
        .rsplit(|c: char| matches!(c, ',' | ';' | '(' | '\n'))
        .next()
        .unwrap_or("")
        .trim();
    if lhs.is_empty() || lhs.contains(char::is_whitespace) {
        return None;
    }
    if !lhs
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || !c.is_ascii())
    {
        return None;
    }
    Some(lhs.to_string())
}

fn is_visible_eval_lhs(lhs: &str) -> bool {
    let var = lhs.rsplit('.').next().unwrap_or(lhs).to_ascii_lowercase();
    for bad in [
        "image", "font", "storage", "file", "path", "ogg", "bgm", "voice", "movie", "graph",
        "sound", "bgv", "se_", "bgs",
    ] {
        if var.contains(bad) {
            return false;
        }
    }
    ["name", "text", "message", "caption", "label", "title", "dialog"]
        .iter()
        .any(|key| var.contains(key))
}

/// Harvest KAG `[tag text="..."]` attributes and `[eval exp="var = '...'"]`
/// string assignments that hold user-visible text (character names, confirm
/// dialogs, etc.). Slot keys identify the tag/attribute/literal ordinal so
/// the applier can rewrite them without touching surrounding code.
fn extract_text_attrs(label: &str, line_idx: usize, line: &str, out: &mut Vec<GameString>) {
    let mut ordinal = 0usize;
    let mut tag_ordinal = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                let attrs = parse_tag_attrs(tag);
                if let Some(tag_name) = tag
                    .strip_prefix('[')
                    .and_then(|s| s.split(|c: char| c.is_whitespace() || c == ']').next())
                {
                    if tag_name == "eval" {
                        if let Some(exp) = attrs
                            .iter()
                            .find(|a| a.name == "exp" && a.literal)
                            .map(|a| a.value.clone())
                        {
                            for (lit_idx, lit) in
                                scan_tjs_literals(&exp).into_iter().enumerate()
                            {
                                if !has_japanese_letters(&lit.value)
                                    || lit.value.trim().is_empty()
                                {
                                    continue;
                                }
                                let Some(lhs) = eval_lhs(&exp, lit.start) else {
                                    continue;
                                };
                                if !is_visible_eval_lhs(&lhs) {
                                    continue;
                                }
                                let value = lit
                                    .value
                                    .replace("\r\n", " ")
                                    .replace('\n', " ")
                                    .replace('\r', " ");
                                push_string(
                                    out,
                                    format!(
                                        "{label}#L{line_idx}:expr:{tag_ordinal}:{lit_idx}"
                                    ),
                                    value,
                                );
                            }
                        }
                    }
                }
                for attr in attrs {
                    if attr.name == "text" && attr.literal {
                        let this_ordinal = ordinal;
                        ordinal += 1;
                        let value = attr.value;
                        if has_japanese_letters(&value) && !value.trim().is_empty() {
                            let value = value
                                .replace("\r\n", " ")
                                .replace('\n', " ")
                                .replace('\r', " ");
                            push_string(
                                out,
                                format!("{label}#L{line_idx}:text:{this_ordinal}"),
                                value,
                            );
                        }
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

// ─── Public extraction ───────────────────────────────────────────────────

fn xp3_filter_enabled(root: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.file_type().map(|t| t.is_file()).unwrap_or(false)
            && e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("xp3dec.tpm")
    })
}

fn collect_archives(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|x| x.eq_ignore_ascii_case("xp3"))
                    .unwrap_or(false)
        })
        .collect();
    out.sort();
    out
}

fn collect_loose_ks(root: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                walk(root, &path, out);
            } else if path
                .extension()
                .map(|x| x.eq_ignore_ascii_case("ks"))
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

