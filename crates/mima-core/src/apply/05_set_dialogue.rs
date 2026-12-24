fn set_dialogue(
    list: &mut [Value],
    start: usize,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    let mut run: Vec<usize> = Vec::new();
    for (i, cmd) in list.iter().enumerate().skip(start) {
        if cmd.get("code").and_then(|v| v.as_i64()) == Some(401) {
            run.push(i);
        } else {
            break;
        }
    }
    if run.is_empty() {
        return false;
    }

    let wrapped;
    let text = if let Some(layout) = layout {
        wrapped = layout.wrap_dialogue(text, dialogue_has_face(list, start));
        wrapped.as_str()
    } else {
        text
    };

    let lines: Vec<&str> = text.split('\n').collect();
    let n = run.len();
    if lines.len() <= n {
        for (k, &ci) in run.iter().enumerate() {
            let line = lines.get(k).copied().unwrap_or("");
            if !set_param(&mut list[ci], 0, line) {
                return false;
            }
        }
    } else {
        // Normally `plan_wrap_inserts` has already added enough commands.
        // This fallback keeps direct calls (and unusual data) safe by joining
        // the overflow into the last line instead of dropping text.
        for k in 0..n.saturating_sub(1) {
            if !set_param(&mut list[run[k]], 0, lines[k]) {
                return false;
            }
        }
        let rest = lines[n - 1..].join("\n");
        if !set_param(&mut list[run[n - 1]], 0, &rest) {
            return false;
        }
    }
    true
}

fn set_param(cmd: &mut Value, index: usize, text: &str) -> bool {
    let Some(params) = cmd.get_mut("parameters").and_then(|p| p.as_array_mut()) else {
        return false;
    };
    if index >= params.len() {
        return false;
    }
    params[index] = Value::String(text.to_string());
    true
}

/// Set a string at a `~`-separated, JSON-pointer-escaped path.
/// Follow a pointer segment, decoding nested JSON stored inside a string and
/// storing it back as a string afterwards. Plugins such as `choices` parse
/// each array item themselves, so the encoded shape must be preserved.
fn set_json_pointer(value: &mut Value, segs: &[&str], text: &str) -> bool {
    let Some((seg, rest)) = segs.split_first() else {
        return false;
    };
    let seg = seg.replace("~0", "~").replace("~1", "/");

    match value {
        Value::Object(map) => {
            let Some(slot) = map.get_mut(&seg) else {
                return false;
            };
            if rest.is_empty() {
                *slot = Value::String(text.to_string());
                true
            } else {
                set_json_pointer(slot, rest, text)
            }
        }
        Value::Array(items) => {
            let Ok(index) = seg.parse::<usize>() else {
                return false;
            };
            let Some(slot) = items.get_mut(index) else {
                return false;
            };
            if rest.is_empty() {
                *slot = Value::String(text.to_string());
                true
            } else {
                set_json_pointer(slot, rest, text)
            }
        }
        Value::String(raw) => {
            let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
                return false;
            };
            if !set_json_pointer(&mut nested, segs, text) {
                return false;
            }
            let Ok(serialized) = serde_json::to_string(&nested) else {
                return false;
            };
            *value = Value::String(serialized);
            true
        }
        _ => false,
    }
}

/// `struct<choices>[]` plugin arguments store each item as a JSON string.
/// Re-encode object items so an already-rewritten choice array keeps working
/// with plugins that call `JSON.parse` on every item.
fn encode_choice_structs(value: &mut Value) {
    if let Value::Array(items) = value {
        for item in items.iter_mut() {
            if item.is_object() {
                if let Ok(serialized) = serde_json::to_string(&*item) {
                    *item = Value::String(serialized);
                }
            }
        }
    }
}

/// Build the new `js/plugins.js` text with plugin-parameter translations.
fn render_plugins_js(
    path: &Path,
    entries: &[(&str, &str)],
) -> anyhow::Result<Option<(String, usize)>> {
    let text = std::fs::read_to_string(path)?;
    let Some(start) = text.find('[') else {
        anyhow::bail!("no plugin array");
    };
    let Some(end) = text.rfind(']') else {
        anyhow::bail!("no plugin array");
    };
    if end <= start {
        anyhow::bail!("malformed plugin array");
    }
    let mut array: Value = serde_json::from_str(&text[start..=end])?;

    let mut changed = 0usize;
    for (rest, translated) in entries {
        if set_plugin_param(&mut array, rest, translated) {
            changed += 1;
        }
    }
    if changed == 0 {
        return Ok(None);
    }

    let plugins = array.as_array().cloned().unwrap_or_default();
    let body: Vec<String> = plugins
        .iter()
        .map(|p| serde_json::to_string(p).unwrap_or_default())
        .collect();
    let mut out = String::with_capacity(text.len() + 1024);
    out.push_str(&text[..start]);
    out.push_str("[\n");
    out.push_str(&body.join(",\n"));
    out.push_str("\n]");
    out.push_str(&text[end + 1..]);

    Ok(Some((out, changed)))
}

/// Replace translated string literals inside one plugin script.
///
/// Each entry key is a byte offset of the opening quote. Literals are
/// parsed again before editing so a changed file is never corrupted; edits
/// are applied back-to-front so offsets stay valid.
fn render_plugin_literal(
    path: &Path,
    entries: &[(&str, &str)],
) -> anyhow::Result<Option<(String, usize)>> {
    let text = std::fs::read_to_string(path)?;
    let bytes = text.as_bytes();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for (rest, translated) in entries {
        let Ok(offset) = rest.parse::<usize>() else {
            continue;
        };
        if offset >= bytes.len()
            || !matches!(bytes[offset], b'"' | b'\'' | b'`')
        {
            continue;
        }
        let Some((_, end)) = crate::jsstr::parse(bytes, offset) else {
            continue;
        };
        let quote = bytes[offset] as char;
        let replacement = format!("{quote}{}{quote}", crate::jsstr::escape(translated, quote));
        edits.push((offset, end, replacement));
    }

    if edits.is_empty() {
        return Ok(None);
    }
    let changed = edits.len();
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = text;
    for (start, end, replacement) in edits {
        out.replace_range(start..end, &replacement);
    }
    Ok(Some((out, changed)))
}

/// Set one `p<index>/<param>[/<pointer>]` key inside the plugin array.
fn set_plugin_param(array: &mut Value, rest: &str, text: &str) -> bool {
    let Some(rest) = rest.strip_prefix('p') else {
        return false;
    };
    let (pi, tail) = match rest.split_once('/') {
        Some(parts) => parts,
        None => return false,
    };
    let Ok(pi) = pi.parse::<usize>() else {
        return false;
    };
    let Some(plugin) = array
        .as_array_mut()
        .and_then(|plugins| plugins.get_mut(pi))
    else {
        return false;
    };
    let Some(params) = plugin
        .get_mut("parameters")
        .and_then(|p| p.as_object_mut())
    else {
        return false;
    };
    let (param, pointer) = match tail.split_once('/') {
        Some((p, ptr)) => (p, Some(ptr)),
        None => (tail, None),
    };
    // Never rewrite resource filenames (imageName, fileName, ...). A stale
    // cache from an older build may still contain these keys; drop them here
    // so applying cannot point plugins at missing pictures or audio.
    if crate::extract::is_resource_param_field(param)
        || pointer
            .map(|ptr| {
                ptr.split('/')
                    .filter(|s| !s.is_empty())
                    .any(crate::extract::is_resource_param_field)
            })
            .unwrap_or(false)
    {
        return false;
    }
    let Some(slot) = params.get_mut(param) else {
        return false;
    };
    match pointer {
        None => {
            *slot = Value::String(text.to_string());
            true
        }
        Some(ptr) => {
            let Some(raw) = slot.as_str() else {
                return false;
            };
            let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
                return false;
            };
            let segs: Vec<&str> = ptr.split('/').filter(|s| !s.is_empty()).collect();
            if !set_json_pointer(&mut nested, &segs, text) {
                return false;
            }
            let Ok(serialized) = serde_json::to_string(&nested) else {
                return false;
            };
            *slot = Value::String(serialized);
            true
        }
    }
}

