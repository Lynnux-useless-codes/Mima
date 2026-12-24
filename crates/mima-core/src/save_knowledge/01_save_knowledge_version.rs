pub const SAVE_KNOWLEDGE_VERSION: u32 = 1;

/// One AI-proposed meaning for a save field.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveMeaning {
    pub label: String,
    /// "likely" | "possible" | "unclear"
    #[serde(default = "default_confidence")]
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
}

fn default_confidence() -> String {
    "possible".into()
}

/// Persisted knowledge for one normalized key path (array indices collapsed
/// to `[]`, e.g. `inventory[].gold`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveFieldKnowledge {
    pub key: String,
    /// User note — authoritative, sent to the AI as context.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// AI guesses. Empty with `explained_at` set means the AI could not make a
    /// supported guess from the available context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meanings: Vec<SaveMeaning>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unclear_reason: String,
    /// Unix seconds when the AI last explained this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explained_at: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// The user note changed after the last AI explanation; the old guess
    /// should be treated as outdated until re-explained.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stale: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Serialize, Deserialize)]
struct SavesHeader {
    version: u32,
    kind: String,
    count: usize,
}

/// Read `saves.jsonl`. A missing or empty file yields an empty map.
pub fn load_save_knowledge(path: &Path) -> Result<BTreeMap<String, SaveFieldKnowledge>> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let file = std::fs::File::open(path)?;
    let mut lines = BufReader::new(file).lines();
    let Some(first) = lines.next() else {
        return Ok(BTreeMap::new());
    };
    let first = first?;
    if first.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let header: SavesHeader = serde_json::from_str(&first)
        .with_context(|| format!("bad header in {}", path.display()))?;
    if header.version != SAVE_KNOWLEDGE_VERSION {
        anyhow::bail!(
            "unsupported saves.jsonl version {} (expected {})",
            header.version,
            SAVE_KNOWLEDGE_VERSION
        );
    }
    let mut map = BTreeMap::new();
    for line in lines {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(record) = serde_json::from_str::<SaveFieldKnowledge>(&line) {
            if !record.key.is_empty() {
                map.insert(record.key.clone(), record);
            }
        }
    }
    Ok(map)
}

/// Write `saves.jsonl` atomically (header + one JSON record per line).
pub fn save_save_knowledge(
    path: &Path,
    map: &BTreeMap<String, SaveFieldKnowledge>,
) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    {
        let file = std::fs::File::create(&tmp)?;
        let mut w = BufWriter::new(file);
        let header = SavesHeader {
            version: SAVE_KNOWLEDGE_VERSION,
            kind: "saves".into(),
            count: map.len(),
        };
        writeln!(w, "{}", serde_json::to_string(&header)?)?;
        for record in map.values() {
            writeln!(w, "{}", serde_json::to_string(record)?)?;
        }
        w.flush()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Normalized field template: array indices become `[]`.
pub fn template_path(path: &[SaveKey]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            SaveKey::Key(k) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(k);
            }
            SaveKey::Index(_) => out.push_str("[]"),
        }
    }
    out
}

pub fn save_entry_template(entry: &SaveEntry) -> String {
    template_path(&entry.path)
}

fn kind_name(kind: SaveKind) -> &'static str {
    match kind {
        SaveKind::Bool => "bool",
        SaveKind::Int => "int",
        SaveKind::Float => "float",
        SaveKind::Str => "string",
    }
}

fn clip_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else if max == 0 {
        String::new()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn sanitize_text(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect()
}

#[derive(Clone)]
struct Group {
    key: String,
    kinds: Vec<SaveKind>,
    count: usize,
    examples: Vec<String>,
    first_path: Vec<SaveKey>,
    first_display: String,
}

fn collect_groups(loaded: &LoadedSave) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for entry in &loaded.entries {
        let key = save_entry_template(entry);
        let text = clip_chars(&sanitize_text(&save_entry_text(&loaded.root, entry)), 60);
        if let Some(&gi) = index.get(&key) {
            let g = &mut groups[gi];
            g.count += 1;
            if !g.kinds.contains(&entry.kind) {
                g.kinds.push(entry.kind);
            }
            if g.examples.len() < 5 && !g.examples.iter().any(|e| e == &text) {
                g.examples.push(text);
            }
        } else {
            index.insert(key.clone(), groups.len());
            groups.push(Group {
                key,
                kinds: vec![entry.kind],
                count: 1,
                examples: vec![text],
                first_path: entry.path.clone(),
                first_display: entry.display.clone(),
            });
        }
    }
    groups
}

fn kinds_label(g: &Group) -> String {
    g.kinds
        .iter()
        .map(|k| kind_name(*k).to_string())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn summarize_value(v: &Value, max: usize) -> String {
    let raw = match v {
        Value::Null => "null".into(),
        Value::Bool(b) => format!("bool {b}"),
        Value::Number(n) => format!("num {n}"),
        Value::String(s) => format!("str {:?}", clip_chars(&sanitize_text(s), max / 2)),
        Value::Array(arr) => {
            let mut s = format!("array[{}]", arr.len());
            if let Some(first) = arr.first() {
                let inner = summarize_value(first, (max * 3 / 4).max(32));
                s.push_str(&format!(" first={inner}"));
            }
            s
        }
        Value::Object(map) => {
            // RPG Maker MV JsonEx arrays are packed into `@c`/`@a` wrappers.
            if map.contains_key("@c") {
                if let Some(Value::Array(items)) = map.get("@a") {
                    let mut s = format!("array[{}]", items.len());
                    if let Some(first) = items.first() {
                        let inner = summarize_value(first, (max * 3 / 4).max(32));
                        s.push_str(&format!(" first={inner}"));
                    }
                    return clip_chars(&sanitize_text(&s), max);
                }
            }
            let visible: Vec<(&String, &Value)> = map
                .iter()
                .filter(|(k, _)| !k.starts_with('@'))
                .collect();
            let mut parts = Vec::new();
            for (k, v) in visible.iter().take(4) {
                let child = summarize_value(v, (max / 2).max(24));
                parts.push(format!("{k}: {child}"));
                if parts.join(", ").chars().count() > max {
                    break;
                }
            }
            let mut s = format!("object{{{}}}", parts.join(", "));
            if visible.len() > 4 {
                s.push_str(&format!(" +{} keys", visible.len() - 4));
            }
            s
        }
    };
    clip_chars(&sanitize_text(&raw), max)
}

fn field_local_context(loaded: &LoadedSave, group: &Group) -> String {
    if group.first_path.is_empty() {
        return String::new();
    }
    let parent_path = &group.first_path[..group.first_path.len() - 1];
    let parent_label = if parent_path.is_empty() {
        "root".to_string()
    } else {
        template_path(parent_path)
    };
    let Some(parent) = crate::savefile::save_value_at(&loaded.root, parent_path) else {
        return format!("parent={parent_label}");
    };
    match parent {
        Value::Object(map) => {
            let target_key = match group.first_path.last() {
                Some(SaveKey::Key(k)) => Some(k.as_str()),
                _ => None,
            };
            let entries: Vec<(&String, &Value)> = map
                .iter()
                .filter(|(k, _)| !k.starts_with('@'))
                .collect();
            let total_entries = entries.len();
            let mut shown = Vec::new();
            if entries.len() <= 12 {
                shown = entries;
            } else {
                for (k, v) in entries.iter().take(6) {
                    shown.push((*k, *v));
                }
                if let Some(tk) = target_key {
                    if let Some((k, v)) = entries.iter().find(|(k, _)| k.as_str() == tk) {
                        if !shown.iter().any(|(sk, _)| sk.as_str() == tk) {
                            shown.push((*k, *v));
                        }
                    }
                }
                for (k, v) in entries.iter().rev().take(3).rev() {
                    if shown.len() >= 12 {
                        break;
                    }
                    if !shown.iter().any(|(sk, _)| sk == k) {
                        shown.push((*k, *v));
                    }
                }
            }
            let mut siblings: Vec<String> = shown
                .iter()
                .map(|(k, v)| format!("{k}={}", summarize_value(v, 120)))
                .collect();
            if total_entries > shown.len() {
                siblings.push(format!("+{} more", total_entries - shown.len()));
            }
            format!("parent={parent_label}; siblings: {}", siblings.join(", "))
        }
        Value::Array(arr) => {
            let sample: Vec<String> = arr
                .iter()
                .take(5)
                .map(|v| summarize_value(v, 80))
                .collect();
            format!(
                "parent={parent_label}; array[{}]: {}",
                arr.len(),
                sample.join(", ")
            )
        }
        other => format!(
            "parent={parent_label}; value={}",
            summarize_value(other, 90)
        ),
    }
}

/// Deterministic field facts shown in the Field info modal (no AI).
#[derive(Clone, Debug)]
pub struct SaveFieldFacts {
    pub key: String,
    pub sample_path: String,
    pub type_label: String,
    pub count: usize,
    pub examples: Vec<String>,
    pub context: String,
}

