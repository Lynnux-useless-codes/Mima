fn plan_wrap_inserts(
    json: &Value,
    file: &str,
    entries: &[(&str, &str)],
    layout: Option<&MessageLayout>,
    sources: &HashMap<String, String>,
) -> InsertPlan {
    // Cache keys use original command indices. When a file has already been
    // wrapped, walk messages in that original order and keep a running offset
    // so later keys are not looked up at the wrong command.
    let mut candidates: Vec<_> = entries
        .iter()
        .filter_map(|(rest, text)| {
            dialogue_key(rest).map(|(event_id, page, start)| {
                (event_id, page, start, *rest, *text)
            })
        })
        .collect();
    candidates.sort_by_key(|(event_id, page, start, _, _)| (*event_id, *page, *start));

    // `json` is the original (unwrapped) page layout: cache keys use its
    // command indices. Do not add cumulative shift when locating entries
    // here — that shift only applies to the live file, after earlier
    // messages have already inserted commands. Looking up `start + shift`
    // in the unwrapped source skipped past later messages and corrupted
    // pages with more than one wrapped message.
    let mut plan = InsertPlan::new();
    for (event_id, page, start, rest, text) in candidates {
        let Some(list) = event_list_ref(json, event_id, page) else {
            continue;
        };
        if start > list.len() {
            continue;
        }
        let current_run = dialogue_run_len(list, start);
        if current_run == 0 {
            continue;
        }

        // Cached sources describe the original line count after wrapping.
        let source = sources
            .get(&format!("{file}#{rest}"))
            .filter(|source| !source.is_empty());
        let original_run = match source {
            Some(source) => source.split('\n').count().max(1),
            None => current_run,
        };
        let wrapped = match layout {
            Some(layout) => layout.wrap_dialogue(text, dialogue_has_face(list, start)),
            None => text.to_string(),
        };
        let lines = wrapped.split('\n').count();
        let desired_run = lines.max(current_run).max(original_run);
        let extra = desired_run.saturating_sub(original_run);
        if extra == 0 && current_run == original_run {
            continue;
        }
        plan.entry((event_id, page)).or_default().push(DialogueInsert {
            start,
            end: start + original_run,
            original_run,
            desired_run,
            extra,
        });
    }
    plan
}

/// Add only the message commands that are not already present. Messages are
/// processed in original order so each insertion is in place before the next
/// index is interpreted. Re-applying must not duplicate existing lines.
fn insert_dialogue_lines(
    json: &mut Value,
    event_id: u64,
    page: usize,
    positions: &mut [DialogueInsert],
) {
    let Some(list) = event_list_mut(json, event_id, page) else {
        return;
    };
    positions.sort_by_key(|item| item.start);

    let mut shift = 0usize;
    for item in positions.iter_mut() {
        let start = item.start + shift;
        let current = dialogue_run_len(list, start);
        if current == 0 || start == 0 {
            continue;
        }
        let existing_extra = current.saturating_sub(item.original_run);
        let missing = item.desired_run.saturating_sub(current);
        if missing > 0 {
            let insert_at = start + current;
            if insert_at <= list.len() {
                let mut line = list[insert_at - 1].clone();
                if let Some(slot) = line
                    .get_mut("parameters")
                    .and_then(|p| p.as_array_mut())
                    .and_then(|p| p.first_mut())
                {
                    *slot = Value::String(String::new());
                }
                for _ in 0..missing {
                    list.insert(insert_at, line.clone());
                }
            }
        }
        // `shifted_rest` sums these per-message shifts, so store only the
        // lines contributed by this message, not the running total.
        let message_shift = existing_extra + missing;
        shift += message_shift;
        item.extra = message_shift;
    }
}

/// Rewrite a command-indexed key after dialog lines were inserted. Cache
/// keys still use the original indices, but the JSON has shifted.
fn shifted_rest(rest: &str, plan: &InsertPlan) -> String {
    let parts: Vec<&str> = rest.split('/').collect();
    let (event_id, page, tail_index) = if parts.len() >= 3
        && parts[0].starts_with('e')
        && parts[1].starts_with('p')
    {
        let Some(id) = parts[0][1..].parse::<u64>().ok() else {
            return rest.to_string();
        };
        let Some(page) = parts[1][1..].parse::<usize>().ok() else {
            return rest.to_string();
        };
        (id, page, 2)
    } else if parts.len() >= 2 {
        // Common-event choice keys are `<id>/c<cmd>`.
        let Some(id) = parts[0].parse::<u64>().ok() else {
            return rest.to_string();
        };
        (id, 0, 1)
    } else {
        return rest.to_string();
    };

    let tail = parts[tail_index];
    let digits_start = match tail.as_bytes().first() {
        Some(b'i' | b'c' | b'n' | b'a') => 1,
        _ => return rest.to_string(),
    };
    let digits_len = tail[digits_start..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if digits_len == 0 {
        return rest.to_string();
    }
    let index = tail[digits_start..digits_start + digits_len]
        .parse::<usize>()
        .unwrap_or(0);
    let shift: usize = plan
        .get(&(event_id, page))
        .map(|positions| {
            positions
                .iter()
                .filter(|item| item.end <= index)
                .map(|item| item.extra)
                .sum()
        })
        .unwrap_or(0);
    if shift == 0 {
        return rest.to_string();
    }

    let new_tail = format!(
        "{}{}{}",
        &tail[..digits_start],
        index + shift,
        &tail[digits_start + digits_len..]
    );
    let mut out = parts;
    out[tail_index] = &new_tail;
    out.join("/")
}

fn set_command(
    list: &mut [Value],
    command: &str,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    // Speaker name: "n<cmd>" -> parameters[4] of a Show Text command.
    if let Some(ci) = command.strip_prefix('n') {
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        let Some(cmd) = list.get_mut(ci) else {
            return false;
        };
        return set_param(cmd, 4, text);
    }

    // Plugin-command argument: "a<cmd>~<arg>[~<pointer>...]".
    if let Some(rest) = command.strip_prefix('a') {
        let segs: Vec<&str> = rest.split('~').collect();
        let (Some(ci), Some(arg)) = (segs.first(), segs.get(1)) else {
            return false;
        };
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        let Some(cmd) = list.get_mut(ci) else {
            return false;
        };
        let Some(params) = cmd.get_mut("parameters").and_then(|p| p.as_array_mut())
        else {
            return false;
        };
        let Some(args) = params.get_mut(3).and_then(|v| v.as_object_mut()) else {
            return false;
        };
        let arg = arg.replace("~0", "~").replace("~1", "/");
        let Some(slot) = args.get_mut(&arg) else {
            return false;
        };
        if segs.len() == 2 {
            *slot = Value::String(text.to_string());
            return true;
        }
        let Some(raw) = slot.as_str() else {
            return false;
        };
        let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
            return false;
        };
        if !set_json_pointer(&mut nested, &segs[2..], text) {
            return false;
        }
        if arg == "choices" {
            encode_choice_structs(&mut nested);
        }
        let Ok(serialized) = serde_json::to_string(&nested) else {
            return false;
        };
        *slot = Value::String(serialized);
        return true;
    }

    if let Some(start) = command.strip_prefix('i') {
        let Ok(start) = start.parse::<usize>() else {
            return false;
        };
        return set_dialogue(list, start, text, layout);
    }
    if let Some(ci) = command.strip_prefix('c') {
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        if ci >= list.len() {
            return false;
        }
        let mut changed = false;
        // The text the game shows at runtime is the choices array of the
        // nearest preceding 102 command. Update that, and the 402 branch's
        // editor copy when present.
        if let Some(index) = list[ci]
            .get("parameters")
            .and_then(|p| p.as_array())
            .and_then(|p| p.first())
            .and_then(Value::as_u64)
        {
            let indent = list[ci].get("indent").and_then(Value::as_i64);
            let pos = {
                let find_show = |match_indent: bool| {
                    list[..ci]
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, c)| {
                            c.get("code").and_then(Value::as_i64) == Some(102)
                                && (!match_indent
                                    || match (
                                        c.get("indent").and_then(Value::as_i64),
                                        indent,
                                    ) {
                                        (Some(a), Some(b)) => a == b,
                                        _ => true,
                                    })
                        })
                        .map(|(index, _)| index)
                };
                find_show(true).or_else(|| find_show(false))
            };
            if let Some(pos) = pos {
                changed |= set_choice(&mut list[pos], index as usize, text);
            }
        }
        changed |= set_param(&mut list[ci], 1, text);
        return changed;
    }
    false
}

/// Set one entry of a Show Choices (102) command's choices array.
fn set_choice(cmd: &mut Value, index: usize, text: &str) -> bool {
    let Some(choices) = cmd
        .get_mut("parameters")
        .and_then(|p| p.as_array_mut())
        .and_then(|p| p.first_mut())
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    let Some(slot) = choices.get_mut(index) else {
        return false;
    };
    *slot = Value::String(text.to_string());
    true
}

/// Replace a run of consecutive `401` (dialogue) commands starting at `start`.
/// Whether the message that starts at `start` draws a face image, which
/// narrows the text area. The face name lives in the nearest preceding 101.
fn dialogue_has_face(list: &[Value], start: usize) -> bool {
    list.get(..start)
        .unwrap_or_default()
        .iter()
        .rev()
        .find(|cmd| cmd.get("code").and_then(Value::as_i64) == Some(101))
        .and_then(|cmd| cmd.get("parameters").and_then(Value::as_array))
        .and_then(|params| params.first())
        .and_then(Value::as_str)
        .map(|name| !name.trim().is_empty())
        .unwrap_or(false)
}

