/// Set one extracted key (the part after `#`) to `text`.
fn set_value(
    json: &mut Value,
    key: &str,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    // Generic harvest keys are JSON pointers: "/events/3/pages/0/...".
    if let Some(pointer) = key.strip_prefix('/') {
        let segs: Vec<&str> = pointer.split('/').collect();
        return set_json_pointer(json, &segs, text);
    }

    // Map display name / game title.
    if key == "displayName" || key == "gameTitle" {
        let Some(slot) = json.get_mut(key) else {
            return false;
        };
        *slot = Value::String(text.to_string());
        return true;
    }

    // System.json terms: "terms/<group>/<index>" or
    // "terms/<group>/<key>" for object groups such as `messages`.
    if let Some(rest) = key.strip_prefix("terms/") {
        let mut parts = rest.splitn(2, '/');
        let (Some(group), Some(idx)) = (parts.next(), parts.next()) else {
            return false;
        };
        let Some(slot) = json.get_mut("terms").and_then(|t| t.get_mut(group)) else {
            return false;
        };
        if let Ok(index) = idx.parse::<usize>() {
            let Some(slot) = slot.as_array_mut().and_then(|a| a.get_mut(index)) else {
                return false;
            };
            *slot = Value::String(text.to_string());
            return true;
        }
        let Some(slot) = slot.as_object_mut().and_then(|m| m.get_mut(idx)) else {
            return false;
        };
        *slot = Value::String(text.to_string());
        return true;
    }

    // System.json type-name groups: "elements/<i>", "skillTypes/<i>", ...
    if let Some((group, idx)) = key.split_once('/') {
        if matches!(
            group,
            "elements" | "skillTypes" | "weaponTypes" | "armorTypes" | "equipTypes"
        ) {
            if let Ok(index) = idx.parse::<usize>() {
                let Some(slot) = json
                    .get_mut(group)
                    .and_then(|v| v.as_array_mut())
                    .and_then(|a| a.get_mut(index))
                else {
                    return false;
                };
                *slot = Value::String(text.to_string());
                return true;
            }
        }
    }

    // Event dialogue / choice: "e<id>/p<page>/i<start>" or ".../c<cmd>".
    // Runtime plugin tags are also stored in event notes and annotations.
    if let Some(rest) = key.strip_prefix('e') {
        let parts: Vec<&str> = rest.split('/').collect();
        let Ok(id) = parts.first().copied().unwrap_or("").parse::<u64>() else {
            return false;
        };
        if parts.len() == 2 {
            let Some(index) = name_pop_index(parts[1]) else {
                return false;
            };
            let Some(ev) = find_event(json, id) else {
                return false;
            };
            let Some(Value::String(note)) = ev.get_mut("note") else {
                return false;
            };
            return replace_name_pop(note, index, text);
        }

        if parts.len() == 4 {
            let Some(index_text) = parts[2].strip_prefix('t') else {
                return false;
            };
            let (Ok(command), Some(index)) =
                (index_text.parse::<usize>(), name_pop_index(parts[3]))
            else {
                return false;
            };
            let Some(ev) = find_event(json, id) else {
                return false;
            };
            let Some(list) = event_list(ev, parts[1]) else {
                return false;
            };
            let Some(Value::String(annotation)) = list
                .get_mut(command)
                .and_then(|cmd| cmd.get_mut("parameters"))
                .and_then(|p| p.as_array_mut())
                .and_then(|p| p.first_mut())
            else {
                return false;
            };
            return replace_name_pop(annotation, index, text);
        }

        if parts.len() != 3 {
            return false;
        }
        let command = parts[2];
        let Some(ev) = find_event(json, id) else {
            return false;
        };
        let Some(list) = event_list(ev, parts[1]) else {
            return false;
        };
        return set_command(list, command, text, layout);
    }

    // CommonEvents choice: "<id>/c<cmd>" (no event/page prefix).
    {
        let mut parts = key.splitn(2, '/');
        let (Some(id), Some(command)) = (parts.next(), parts.next()) else {
            return false;
        };
        if command.starts_with('c') {
            if let Ok(id) = id.parse::<u64>() {
                if json.is_array() {
                    let list = json
                        .as_array_mut()
                        .and_then(|events| {
                            events.iter_mut().find(|e| {
                                e.get("id").and_then(|v| v.as_u64()) == Some(id)
                            })
                        })
                        .and_then(|ev| ev.get_mut("list"))
                        .and_then(|l| l.as_array_mut());
                    if let Some(list) = list {
                        return set_command(list, command, text, layout);
                    }
                }
            }
        }
    }

    // Named record field: "<id>/<field>" (Actors, Items, States, ...).
    let mut parts = key.splitn(2, '/');
    let (Some(id), Some(field)) = (parts.next(), parts.next()) else {
        return false;
    };
    let Ok(id) = id.parse::<u64>() else {
        return false;
    };
    if field.contains('/') || field.is_empty() {
        return false;
    }
    let Some(record) = json.as_array_mut().and_then(|records| {
        records
            .iter_mut()
            .find(|r| r.get("id").and_then(|v| v.as_u64()) == Some(id))
    }) else {
        return false;
    };
    let Some(slot) = record.get_mut(field) else {
        return false;
    };
    *slot = Value::String(text.to_string());
    true
}

fn name_pop_index(key: &str) -> Option<usize> {
    let rest = key.strip_prefix("namePop")?;
    if rest.is_empty() {
        Some(0)
    } else {
        rest.parse::<usize>().ok()
    }
}

/// Replace the floating-label token of the `index`-th `<namePop:...>` tag.
///
/// TMNamePop splits the tag value on ASCII spaces and reads only the first
/// token as the label. English labels normally contain spaces, so convert
/// them to ideographic spaces (already used by Japanese labels) to keep the
/// numeric/color arguments in their original positions.
fn replace_name_pop(text: &mut String, index: usize, replacement: &str) -> bool {
    let Some(tag) = name_pop_tags(text).into_iter().nth(index) else {
        return false;
    };
    let safe: String = replacement
        .chars()
        .map(|c| match c {
            ' ' | '\t' | '\n' | '\r' => '\u{3000}',
            _ => c,
        })
        .collect();
    let mut out = String::with_capacity(
        text.len() + safe.len().saturating_sub(tag.name_end - tag.value_start),
    );
    out.push_str(&text[..tag.value_start]);
    out.push_str(&safe);
    out.push_str(&text[tag.name_end..]);
    *text = out;
    true
}

/// Find an event by id in either a map (`events`) or CommonEvents array.
fn find_event(json: &mut Value, id: u64) -> Option<&mut Value> {
    let events = if json.is_array() {
        json.as_array_mut()?
    } else {
        json.get_mut("events")?.as_array_mut()?
    };
    events
        .iter_mut()
        .find(|e| e.get("id").and_then(|v| v.as_u64()) == Some(id))
}

/// Command list of an event: the top-level list for CommonEvents (where the
/// `p0` part is ignored), or the selected page list for maps and Troops.
fn event_list<'a>(ev: &'a mut Value, page: &str) -> Option<&'a mut Vec<Value>> {
    if ev.get("list").is_some() {
        return ev.get_mut("list")?.as_array_mut();
    }
    let page = page.strip_prefix('p')?.parse::<usize>().ok()?;
    ev.get_mut("pages")?
        .as_array_mut()?
        .get_mut(page)?
        .get_mut("list")?
        .as_array_mut()
}

fn find_event_ref<'a>(json: &'a Value, event_id: u64) -> Option<&'a Value> {
    let events = if let Some(array) = json.as_array() {
        array
    } else {
        json.get("events")?.as_array()?
    };
    events
        .iter()
        .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))
}

fn find_event_ref_mut<'a>(json: &'a mut Value, event_id: u64) -> Option<&'a mut Value> {
    let events = if json.is_array() {
        json.as_array_mut()?
    } else {
        json.get_mut("events")?.as_array_mut()?
    };
    events
        .iter_mut()
        .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))
}

/// Original command lists are needed before any dialog lines are inserted.
/// Handles maps (`events[].pages[].list`), CommonEvents (`[].list`) and
/// Troops (`[].pages[].list`).
fn event_list_ref<'a>(json: &'a Value, event_id: u64, page: usize) -> Option<&'a [Value]> {
    let event = find_event_ref(json, event_id)?;
    if let Some(list) = event.get("list") {
        return list.as_array().map(Vec::as_slice);
    }
    event
        .get("pages")?
        .as_array()?
        .get(page)?
        .get("list")?
        .as_array()
        .map(Vec::as_slice)
}

fn event_list_mut<'a>(
    json: &'a mut Value,
    event_id: u64,
    page: usize,
) -> Option<&'a mut Vec<Value>> {
    let event = find_event_ref_mut(json, event_id)?;
    if event.get("list").is_some() {
        return event.get_mut("list")?.as_array_mut();
    }
    event
        .get_mut("pages")?
        .as_array_mut()?
        .get_mut(page)?
        .get_mut("list")?
        .as_array_mut()
}

/// Original source text by cache key. Used to recover command indices after
/// wrapping has inserted extra `401` commands into a game file.
fn load_sources(path: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            Some((
                value.get("key")?.as_str()?.to_string(),
                value.get("source")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Extra `401` commands needed for one message in an event/page.
#[derive(Clone, Copy)]
struct DialogueInsert {
    /// Original index of the first `401` command (from the cache key).
    start: usize,
    /// Original index just past the message run.
    end: usize,
    /// Original number of lines, from the cached source when available.
    original_run: usize,
    /// Number of message lines the file should have after applying.
    desired_run: usize,
    /// Final command-index shift after this insertion (filled in by apply).
    extra: usize,
}

type InsertPlan = BTreeMap<(u64, usize), Vec<DialogueInsert>>;

/// Count the consecutive `401` commands that make up one message.
fn dialogue_run_len(list: &[Value], start: usize) -> usize {
    list.iter()
        .skip(start)
        .take_while(|cmd| cmd.get("code").and_then(Value::as_i64) == Some(401))
        .count()
}

/// Parse the dialogue key `e<id>/p<page>/i<start>`.
fn dialogue_key(rest: &str) -> Option<(u64, usize, usize)> {
    let mut parts = rest.split('/');
    let id = parts.next()?.strip_prefix('e')?.parse::<u64>().ok()?;
    let page = parts.next()?.strip_prefix('p')?.parse::<usize>().ok()?;
    let start = parts.next()?.strip_prefix('i')?.parse::<usize>().ok()?;
    parts.next().is_none().then_some((id, page, start))
}

