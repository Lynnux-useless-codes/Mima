/// Translate items in batches via the selected AI provider, invoking
/// `on_batch` after every batch. A failing or content-denied batch is split
/// recursively so allowed strings still get translated and only the refused
/// string(s) are marked denied.
pub fn translate_batch(
    opts: &TranslateOptions,
    items: &[TranslateItem],
    batch_size: usize,
    control: &TranslateControl,
    on_batch: &mut dyn FnMut(BatchOutcome),
) -> anyhow::Result<()> {
    let batch_size = batch_size.max(1);
    let ranges = batch_ranges(items, batch_size);
    for (start, end) in ranges {
        let chunk = &items[start..end];
        process_chunk(opts, chunk, control, on_batch)?;
        if control.is_cancelled() {
            break;
        }
    }
    eprintln!("[mima] finished translating {} items", items.len());
    Ok(())
}

/// Split items into batches, preferring a nearby file/scene boundary
/// (`group`) instead of cutting through the middle of a long conversation when
/// a reasonably sized boundary exists in the second half of the window.
fn batch_ranges(items: &[TranslateItem], batch_size: usize) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    while start < items.len() {
        let end_limit = (start + batch_size).min(items.len());
        let mut end = end_limit;
        if batch_size >= 2 {
            let min_size = (batch_size / 2).max(1);
            if end - start > min_size {
                for i in (start + min_size..end).rev() {
                    if items[i].group.is_some() && items[i].group != items[i - 1].group {
                        end = i;
                        break;
                    }
                }
            }
        }
        ranges.push((start, end));
        start = end;
    }
    ranges
}

fn glossary_block_from(entries: &[&crate::glossary::GlossaryEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut block = String::from(
        "\nGlossary — these terms are project-approved. Whenever a source term appears, use its target exactly as given. Character metadata in parentheses (gender, relations, note) is authoritative for pronouns and relationships:\n",
    );
    for entry in entries.iter().take(200) {
        if entry.source.trim().is_empty() || entry.target.trim().is_empty() {
            continue;
        }
        block.push_str(&entry.prompt_line());
    }
    block
}

/// Backwards-compatible Ollama vision check; the shared implementation lives
/// on [`crate::provider::ProviderConfig::require_vision`].
pub fn require_vision_model(host: &str, model: &str) -> anyhow::Result<()> {
    crate::provider::ProviderConfig::ollama(host, model).require_vision()
}

/// Lightweight Ollama reachability check via `/api/version`.
///
/// Do not use `/api/tags` for periodic health checks: enumerating installed
/// models walks the model store and can take many seconds on slow disks.
pub fn ollama_version(host: &str) -> anyhow::Result<String> {
    crate::provider::ProviderConfig::ollama(host, "").health()
}

/// List installed model names via Ollama's /api/tags.
/// This walks Ollama's model store, so it can be slow on cold or remote
/// filesystems; use [`ollama_version`] for health checks.
pub fn ollama_tags(host: &str) -> anyhow::Result<Vec<String>> {
    Ok(crate::provider::ProviderConfig::ollama(host, "")
        .list_models()?
        .into_iter()
        .map(|m| m.id)
        .collect())
}

fn parse_answer(content: &str) -> anyhow::Result<std::collections::HashMap<String, String>> {
    // try direct parse
    if let Ok(v) = serde_json::from_str::<Value>(content) {
        return extract_translations(&v);
    }

    // try stripping code fences
    let stripped = content
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    if let Ok(v) = serde_json::from_str::<Value>(stripped) {
        return extract_translations(&v);
    }

    // try finding JSON object boundaries
    if let Some(start) = content.find('{') {
        if let Some(end) = content.rfind('}') {
            if end > start {
                if let Ok(v) = serde_json::from_str::<Value>(&content[start..=end]) {
                    return extract_translations(&v);
                }
            }
        }
    }

    // Last resort: scan for "<digits>": "<value>" pairs, tolerating missing
    // commas, stray text and literal newlines inside values.
    let salvaged = salvage_pairs(content);
    if !salvaged.is_empty() {
        eprintln!("[mima] salvaged {} pairs from malformed answer", salvaged.len());
        return Ok(salvaged);
    }

    anyhow::bail!("could not parse model answer")
}

/// Lenient scanner for `"<id>": "<text>"` pairs in a possibly-malformed JSON
/// blob. Ids are decimal string keys (our string indices).
fn salvage_pairs(content: &str) -> std::collections::HashMap<String, String> {
    let chars: Vec<char> = content.chars().collect();
    let mut out = std::collections::HashMap::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '"' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && chars[j] != '"' {
            j += 1;
        }
        if j >= chars.len() {
            break;
        }
        let key: String = chars[i + 1..j].iter().collect();
        let mut k = j + 1;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k >= chars.len() || chars[k] != ':' {
            i = j + 1;
            continue;
        }
        k += 1;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k >= chars.len() || chars[k] != '"' {
            i = j + 1;
            continue;
        }
        let mut val = String::new();
        let mut v = k + 1;
        let mut closed = false;
        while v < chars.len() {
            match chars[v] {
                '\\' if v + 1 < chars.len() => {
                    let c = chars[v + 1];
                    match c {
                        'n' => {
                            val.push('\n');
                            v += 2;
                        }
                        't' => {
                            val.push('\t');
                            v += 2;
                        }
                        'r' => {
                            val.push('\r');
                            v += 2;
                        }
                        '"' => {
                            val.push('"');
                            v += 2;
                        }
                        '\\' => {
                            val.push('\\');
                            v += 2;
                        }
                        'u' => {
                            if v + 5 < chars.len() {
                                let hex: String = chars[v + 2..v + 6].iter().collect();
                                if let Ok(n) = u32::from_str_radix(&hex, 16) {
                                    if let Some(ch) = char::from_u32(n) {
                                        val.push(ch);
                                    }
                                }
                                v += 6;
                            } else {
                                v += 2;
                            }
                        }
                        other => {
                            val.push(other);
                            v += 2;
                        }
                    }
                }
                '"' => {
                    closed = true;
                    v += 1;
                    break;
                }
                '\n' | '\r' => {
                    val.push(' ');
                    v += 1;
                }
                c => {
                    val.push(c);
                    v += 1;
                }
            }
        }
        if closed && !key.is_empty() && key.chars().all(|c| c.is_ascii_digit()) {
            out.insert(key, val);
        }
        i = v.max(i + 1);
    }
    out
}

fn extract_translations(v: &Value) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let mut map = std::collections::HashMap::new();

    // {"t": {"id": "text"}}
    if let Some(t) = v.get("t").and_then(|t| t.as_object()) {
        for (id, val) in t {
            if let Some(text) = val.as_str() {
                map.insert(id.clone(), text.to_string());
            }
        }
        return Ok(map);
    }

    // bare {"id": "text"}
    if let Some(obj) = v.as_object() {
        for (id, val) in obj {
            if let Some(text) = val.as_str() {
                map.insert(id.clone(), text.to_string());
            }
        }
    }

    Ok(map)
}

