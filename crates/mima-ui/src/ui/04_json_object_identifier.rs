fn json_object_identifier(map: &Map<String, Value>) -> Option<String> {
    for preferred in ["id", "name", "title", "label", "key"] {
        if let Some(v) = map.get(preferred) {
            if let Some(s) = json_scalar_text(v) {
                return Some(s);
            }
        }
    }
    for (k, v) in map {
        let kl = k.to_ascii_lowercase();
        if matches!(kl.as_str(), "id" | "name" | "title" | "label") {
            if let Some(s) = json_scalar_text(v) {
                return Some(s);
            }
        }
    }
    None
}

fn json_object_description(map: &Map<String, Value>) -> Option<String> {
    for preferred in ["description", "desc", "summary"] {
        if let Some(v) = map.get(preferred) {
            if let Some(s) = json_scalar_text(v) {
                return Some(clip_ui_text(&s, 200));
            }
        }
    }
    None
}

/// RPG Maker JsonEx wraps arrays as `{"@c": id, "@a": [...]}`. When browsing
/// an RPG Maker save, expose the wrapped array transparently.
fn rpgmaker_array_items(value: &Value, rpg_maker: bool) -> Option<&[Value]> {
    if !rpg_maker {
        return None;
    }
    let map = value.as_object()?;
    if !map.contains_key("@c") {
        return None;
    }
    match map.get("@a") {
        Some(Value::Array(items)) => Some(items.as_slice()),
        _ => None,
    }
}

/// JsonEx circular/repeated references are stored as `{"@r": id}` pointers.
/// They have no editable children and must not be navigated into.
fn is_rpgmaker_reference(value: &Value, rpg_maker: bool) -> bool {
    if !rpg_maker {
        return false;
    }
    value
        .as_object()
        .map(|map| map.len() == 1 && map.contains_key("@r"))
        .unwrap_or(false)
}

fn push_save_scope_child(
    out: &mut Vec<SaveListRow>,
    leaf_index: &HashMap<String, usize>,
    scope: &[mima_core::SaveKey],
    segment: mima_core::SaveKey,
    value: &Value,
    rpg_maker: bool,
    es3: bool,
) {
    if value.is_null() || is_rpgmaker_reference(value, rpg_maker) {
        return;
    }
    let wrapper_items = rpgmaker_array_items(value, rpg_maker);
    let is_container = wrapper_items.is_some() || value.is_object() || value.is_array();
    if is_container {
        if rpg_maker && wrapper_items.is_none() {
            if let Some(map) = value.as_object() {
                if !map.is_empty() && map.keys().all(|k| k.starts_with('@')) {
                    return;
                }
            }
        }
        let is_array = wrapper_items.is_some() || value.is_array();
        let count = if let Some(items) = wrapper_items {
            items.len()
        } else if let Some(a) = value.as_array() {
            a.len()
        } else if let Some(m) = value.as_object() {
            if rpg_maker || es3 {
                m.keys()
                    .filter(|k| !((rpg_maker && k.starts_with('@')) || (es3 && k.as_str() == "__type")))
                    .count()
            } else {
                m.len()
            }
        } else {
            0
        };
        let base = scope_segment_label(&segment);
        let (title, subline) = if is_array {
            (base, String::new())
        } else {
            match value {
                Value::Object(obj) => {
                    let ident = json_object_identifier(obj);
                    let title = if matches!(segment, mima_core::SaveKey::Index(_)) {
                        match ident {
                            Some(id) => format!("{base}  {}", clip_ui_text(&id, 70)),
                            None => base,
                        }
                    } else {
                        base
                    };
                    (title, json_object_description(obj).unwrap_or_default())
                }
                _ => (base, String::new()),
            }
        };
        let kind_label = if is_array { "array" } else { "object" };
        let count_text = format!(
            "{} {}{}  →",
            count,
            if is_array { "item" } else { "field" },
            if count == 1 { "" } else { "s" }
        );
        let mut path = scope.to_vec();
        path.push(segment);
        out.push(SaveListRow::Container(SaveScopeContainer {
            path,
            title,
            subline,
            kind_label,
            count_text,
        }));
    } else {
        let seg_id = scope_segment_id(&segment);
        if let Some(idx) = leaf_index.get(&seg_id) {
            out.push(SaveListRow::Leaf {
                idx: *idx,
                label: scope_segment_label(&segment),
            });
        }
    }
}

fn build_save_scope_view(
    root: &Value,
    rows: &[SaveRowState],
    scope: &[mima_core::SaveKey],
    format: &mima_core::SaveFormat,
) -> SaveScopeView {
    let rpg_maker = matches!(format, mima_core::SaveFormat::RpgMakerMv);
    let es3 = matches!(format, mima_core::SaveFormat::Es3(_));
    let mut leaf_index: HashMap<String, usize> = HashMap::new();
    let mut leaf_count = 0usize;
    for (idx, row) in rows.iter().enumerate() {
        let path = &row.entry.path;
        if path.len() <= scope.len() || &path[..scope.len()] != scope {
            continue;
        }
        leaf_count += 1;
        if path.len() == scope.len() + 1 {
            if let Some(last) = path.last() {
                leaf_index.entry(scope_segment_id(last)).or_insert(idx);
            }
        }
    }
    let Some(scope_val) = mima_core::save_value_at(root, scope) else {
        return SaveScopeView {
            rows: Vec::new(),
            leaf_count: 0,
        };
    };
    let mut out = Vec::new();
    match scope_val {
        Value::Object(map) => {
            for (k, v) in map {
                if (rpg_maker && k.starts_with('@')) || (es3 && k == "__type") {
                    continue;
                }
                push_save_scope_child(
                    &mut out,
                    &leaf_index,
                    scope,
                    mima_core::SaveKey::Key(k.clone()),
                    v,
                    rpg_maker,
                    es3,
                );
            }
        }
        Value::Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                push_save_scope_child(
                    &mut out,
                    &leaf_index,
                    scope,
                    mima_core::SaveKey::Index(i),
                    v,
                    rpg_maker,
                    es3,
                );
            }
        }
        _ => {}
    }
    SaveScopeView {
        rows: out,
        leaf_count,
    }
}

fn save_add_type_of(v: &Value) -> SaveAddType {
    match v {
        Value::Bool(_) => SaveAddType::Bool,
        Value::Number(n) => {
            if n.is_f64() {
                SaveAddType::Float
            } else {
                SaveAddType::Int
            }
        }
        Value::String(_) => SaveAddType::Text,
        Value::Array(_) => SaveAddType::Array,
        Value::Object(_) => SaveAddType::Object,
        Value::Null => SaveAddType::Text,
    }
}

fn save_key_looks_unique(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k == "id"
        || k == "guid"
        || k == "uuid"
        || k.ends_with("_id")
        || k.ends_with("guid")
        || k.ends_with("uuid")
        || (k.len() > 2
            && k.ends_with("id")
            && !matches!(k.as_str(), "grid" | "void" | "valid" | "invalid" | "solid" | "liquid")
            && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
}

/// Convert RPG Maker JsonEx values into plain JSON for template/field
/// inference: unwrap `@a` arrays and drop `@c`/`@`/`@r` metadata.
fn inference_logical_value(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            if map.contains_key("@c") {
                if let Some(Value::Array(items)) = map.get("@a") {
                    return Value::Array(
                        items.iter().map(inference_logical_value).collect(),
                    );
                }
            }
            let mut out = Map::new();
            for (k, value) in map {
                if k.starts_with('@') {
                    continue;
                }
                out.insert(k.clone(), inference_logical_value(value));
            }
            Value::Object(out)
        }
        Value::Array(items) => {
            Value::Array(items.iter().map(inference_logical_value).collect())
        }
        _ => v.clone(),
    }
}

fn save_json_summary(v: &Value, max: usize) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let cleaned: String = s
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            format!("\"{}\"", clip_ui_text(&cleaned, max))
        }
        Value::Array(a) => format!(
            "[{} item{}]",
            a.len(),
            if a.len() == 1 { "" } else { "s" }
        ),
        Value::Object(o) => format!(
            "{{{} field{}}}",
            o.len(),
            if o.len() == 1 { "" } else { "s" }
        ),
    }
}

fn inferred_summary_for_value(v: &Value) -> String {
    format!(
        "{} = {}",
        save_add_type_of(v).label(),
        save_json_summary(v, 40)
    )
}

fn majority_save_add_type(vals: &[&Value]) -> SaveAddType {
    let mut best = SaveAddType::Text;
    let mut best_count = 0usize;
    for ty in SaveAddType::ALL {
        let count = vals
            .iter()
            .filter(|v| save_add_type_of(v) == ty)
            .count();
        if count > best_count {
            best_count = count;
            best = ty;
        }
    }
    best
}

fn all_distinct_values(vals: &[&Value]) -> bool {
    for i in 0..vals.len() {
        for j in (i + 1)..vals.len() {
            if vals[i] == vals[j] {
                return false;
            }
        }
    }
    true
}

