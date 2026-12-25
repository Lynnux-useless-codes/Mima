// Helpers for the TyranoScript built-in language pack mode.

pub(crate) const MIMA_LANG_SET_LINE: &str = "[lang_set name=\"mima\"]";

pub(crate) fn is_mima_lang_set_line(line: &str) -> bool {
    line.trim() == MIMA_LANG_SET_LINE
}

/// Prepend `[lang_set name="mima"]` to a bootstrap scenario once.
pub(crate) fn inject_tyrano_lang_set(bytes: &[u8]) -> Result<Vec<u8>> {
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    if text
        .split('\n')
        .any(|line| is_mima_lang_set_line(line.strip_suffix('\r').unwrap_or(line)))
    {
        return Ok(bytes.to_vec());
    }
    let mut out = String::with_capacity(text.len() + 32);
    out.push_str(MIMA_LANG_SET_LINE);
    out.push('\n');
    out.push_str(&text);
    Ok(crate::kirikiri::encode_script(&out, encoding, &bom))
}

/// Remove Mima's bootstrap tag when switching a project to forced direct
/// replacement mode.
pub(crate) fn strip_tyrano_lang_set(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for piece in text.split_inclusive('\n') {
        let (content, _) = crate::kirikiri::split_line_piece(piece);
        if is_mima_lang_set_line(content) {
            changed = true;
            continue;
        }
        out.push_str(piece);
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(crate::kirikiri::encode_script(&out, encoding, &bom)))
}

pub(crate) fn effective_scenario_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .filter(|line| {
            let content = line.strip_suffix('\r').unwrap_or(line);
            !is_mima_lang_set_line(content)
        })
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

fn parse_attr(tag: &str, name: &str) -> Option<String> {
    crate::kirikiri::parse_tag_attrs(tag)
        .into_iter()
        .find(|a| a.name == name)
        .map(|a| a.value)
}

fn scenario_from_index_value(value: &str) -> String {
    let value = value.trim().trim_matches(['"', '\'']);
    if value.is_empty() {
        return "first.ks".to_string();
    }
    let without_query = value
        .split(['?', '#'])
        .next()
        .unwrap_or(value)
        .replace('\\', "/");
    let lower = without_query.to_ascii_lowercase();
    if let Some(idx) = lower.find("data/scenario/") {
        let rest = &without_query[idx + "data/scenario/".len()..];
        if !rest.is_empty() {
            return rest.to_string();
        }
    }
    let trimmed = without_query.trim_start_matches("./");
    if let Some(rest) = trimmed.strip_prefix("data/scenario/") {
        return rest.to_string();
    }
    if trimmed.ends_with(".ks") && !trimmed.contains("://") {
        return trimmed.trim_start_matches('/').to_string();
    }
    trimmed
        .rsplit('/')
        .next()
        .unwrap_or("first.ks")
        .to_string()
}

fn parse_first_scenario_from_index(text: &str) -> Option<String> {
    let marker = "first_scenario_file";
    let pos = text.find(marker)?;
    let start = text[..pos].rfind('<').unwrap_or(0);
    let end = text[pos..].find('>').map(|i| pos + i + 1).unwrap_or(text.len());
    let tag = &text[start..end];
    let value = parse_attr(tag, "value")?;
    Some(scenario_from_index_value(&value))
}

/// Locate the scenario Tyrano loads at startup (`first_scenario_file` in
/// `index.html`, defaulting to `first.ks`) and return its extraction label.
pub(crate) fn tyrano_entry_scenario_label(root: &Path) -> Option<String> {
    if let Some(archive) = find_tyrano_asar(root) {
        let archive_rel = archive
            .strip_prefix(root)
            .unwrap_or(&archive)
            .to_string_lossy()
            .replace('\\', "/");
        let info = read_asar_info(&archive).ok()?;
        let entries = list_asar_files(&info.header);
        let index = entries
            .iter()
            .find(|f| f.path.eq_ignore_ascii_case("index.html"))
            .and_then(|f| read_asar_entry(&archive, info.data_base, f).ok())
            .map(|bytes| {
                let (text, _, _) = crate::kirikiri::decode_script(&bytes);
                text
            });
        let scenario = index
            .as_deref()
            .and_then(parse_first_scenario_from_index)
            .unwrap_or_else(|| "first.ks".to_string());
        let wanted = format!("data/scenario/{scenario}");
        if entries
            .iter()
            .any(|f| f.path.eq_ignore_ascii_case(&wanted))
        {
            return Some(format!("{archive_rel}/{wanted}"));
        }
        return None;
    }
    let (base, prefix) = find_tyrano_loose(root)?;
    let index = std::fs::read(base.join("index.html"))
        .ok()
        .map(|bytes| {
            let (text, _, _) = crate::kirikiri::decode_script(&bytes);
            text
        });
    let scenario = index
        .as_deref()
        .and_then(parse_first_scenario_from_index)
        .unwrap_or_else(|| "first.ks".to_string());
    let rel = format!("data/scenario/{scenario}");
    if base.join(&rel).is_file() {
        Some(format!("{prefix}{rel}"))
    } else {
        None
    }
}

/// Split a Tyrano text line into text chunks (one per gap around tags) and
/// exact `[tag]` tokens, mirroring the engine parser's text/tag separation.
pub(crate) fn split_line_parts(line: &str) -> (Vec<String>, Vec<String>) {
    let mut chunks = vec![String::new()];
    let mut tags = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        let ch = line[i..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, i) {
                tags.push(line[i..end].to_string());
                chunks.push(String::new());
                i = end;
                continue;
            }
        }
        if ch == '\\' {
            i += 1;
            if i < line.len() {
                let next = line[i..].chars().next().unwrap();
                chunks.last_mut().unwrap().push(next);
                i += next.len_utf8();
            }
            continue;
        }
        chunks.last_mut().unwrap().push(ch);
        i += ch.len_utf8();
    }
    (chunks, tags)
}

#[derive(Clone, Debug)]
pub(crate) struct RawAttrContext {
    pub(crate) attr_name: String,
    pub(crate) ordinal: usize,
    pub(crate) tag_name: String,
    pub(crate) value: String,
    pub(crate) chara_name: Option<String>,
}

pub(crate) fn collect_attr_contexts(line: &str) -> Vec<RawAttrContext> {
    let mut out = Vec::new();
    let mut ordinals: HashMap<String, usize> = HashMap::new();
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                let tag_name = tag
                    .strip_prefix('[')
                    .unwrap_or(tag)
                    .split(|c: char| c.is_whitespace() || c == ']')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let attrs = crate::kirikiri::parse_tag_attrs(tag);
                let chara_name = if tag_name == "chara_new" {
                    attrs
                        .iter()
                        .find(|a| a.name == "name")
                        .map(|a| a.value.clone())
                } else {
                    None
                };
                for attr in attrs {
                    if !attr.literal
                        || !matches!(attr.name.as_str(), "text" | "jname" | "val")
                    {
                        continue;
                    }
                    let ord = ordinals.entry(attr.name.clone()).or_insert(0);
                    let ordinal = *ord;
                    *ord += 1;
                    out.push(RawAttrContext {
                        attr_name: attr.name,
                        ordinal,
                        tag_name: tag_name.clone(),
                        value: attr.value,
                        chara_name: chara_name.clone(),
                    });
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    out
}

pub(crate) fn tyrano_scenario_name(label: &str) -> Option<String> {
    let path = match split_tyrano_path(label) {
        Some((_, internal)) => internal,
        None => label,
    };
    let lower = path.to_ascii_lowercase();
    let prefix = "data/scenario/";
    if lower.starts_with(prefix) {
        Some(path[prefix.len()..].to_string())
    } else if let Some(idx) = lower.find(prefix) {
        Some(path[idx + prefix.len()..].to_string())
    } else {
        None
    }
}

pub(crate) fn read_tyrano_label_bytes(root: &Path, label: &str) -> Result<Vec<u8>> {
    if split_tyrano_path(label).is_some() {
        return read_archive_entry_bytes(root, label);
    }
    let (base, prefix) = find_tyrano_loose(root)
        .ok_or_else(|| anyhow!("loose TyranoScript project folder not found"))?;
    let rel = label.strip_prefix(&prefix).unwrap_or(label);
    std::fs::read(base.join(rel)).with_context(|| format!("cannot read {label}"))
}

pub(crate) fn load_tyrano_cache_sources(backup_dir: &Path) -> HashMap<String, String> {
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

pub(crate) fn read_tyrano_lang_word(root: &Path) -> Option<serde_json::Value> {
    let text = read_tyrano_config_text(root, "tyrano/lang.js")?;
    let (start, end) = lang_object_range(&text)?;
    let value: serde_json::Value = serde_json::from_str(&text[start..end]).ok()?;
    value.get("word").cloned()
}

pub(crate) fn replace_json_string_path(
    value: &mut serde_json::Value,
    path: &[String],
    new: &str,
) -> bool {
    let Some(first) = path.first() else {
        return false;
    };
    let next = &path[1..];
    match value {
        serde_json::Value::Object(map) => {
            let Some(child) = map.get_mut(first) else {
                return false;
            };
            if next.is_empty() {
                if child.is_string() {
                    *child = serde_json::Value::String(new.to_string());
                    return true;
                }
                return false;
            }
            replace_json_string_path(child, next, new)
        }
        serde_json::Value::Array(items) => {
            let Ok(index) = first.parse::<usize>() else {
                return false;
            };
            let Some(child) = items.get_mut(index) else {
                return false;
            };
            if next.is_empty() {
                if child.is_string() {
                    *child = serde_json::Value::String(new.to_string());
                    return true;
                }
                return false;
            }
            replace_json_string_path(child, next, new)
        }
        _ => false,
    }
}
