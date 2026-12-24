/// Troop battle events: each troop has pages whose command lists contain
/// battle dialogue, choices and plugin commands.
fn extract_troops(json: &Value, strings: &mut Vec<GameString>) {
    let troops = match json.as_array() {
        Some(t) => t,
        None => return,
    };

    for troop in troops.iter().filter(|t| !t.is_null()) {
        let troop_id = troop.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        let pages = match troop.get("pages").and_then(|v| v.as_array()) {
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
                        flush_dialogue(
                            strings,
                            "Troops.json",
                            troop_id,
                            pi,
                            text_start,
                            &mut text_buf,
                        );
                        if let Some(text) = choice_text(list, ci, cmd) {
                            push_string(
                                strings,
                                format!("Troops.json#e{troop_id}/p{pi}/c{ci}"),
                                text,
                            );
                        }
                    }
                    _ => {
                        flush_dialogue(
                            strings,
                            "Troops.json",
                            troop_id,
                            pi,
                            text_start,
                            &mut text_buf,
                        );
                        extract_command_extras(
                            strings,
                            "Troops.json",
                            troop_id,
                            pi,
                            ci,
                            cmd,
                        );
                    }
                }
            }
            flush_dialogue(
                strings,
                "Troops.json",
                troop_id,
                pi,
                text_start,
                &mut text_buf,
            );
        }
    }
}

fn extract_common_events(json: &Value, strings: &mut Vec<GameString>) {
    let events = match json.as_array() {
        Some(e) => e,
        None => return,
    };

    for ev in events.iter().filter(|e| !e.is_null()) {
        let ev_id = ev.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        let list = match ev.get("list").and_then(|v| v.as_array()) {
            Some(l) => l,
            None => continue,
        };

        let mut text_buf: Vec<String> = Vec::new();
        let mut text_start = 0usize;

        for (ci, cmd) in list.iter().enumerate() {
            let code = cmd.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
            match code {
                401 => {
                    if text_buf.is_empty() {
                        text_start = ci;
                    }
                    if let Some(p) = cmd.get("parameters").and_then(|v| v.as_array()) {
                        if let Some(text) = p.first().and_then(|v| v.as_str()) {
                            text_buf.push(text.to_string());
                        }
                    }
                }
                402 => {
                    flush_dialogue(strings, "CommonEvents.json", ev_id, 0, text_start, &mut text_buf);
                    if let Some(text) = choice_text(list, ci, cmd) {
                        push_string(
                            strings,
                            format!("CommonEvents.json#{ev_id}/c{ci}"),
                            text,
                        );
                    }
                }
                _ => {
                    flush_dialogue(strings, "CommonEvents.json", ev_id, 0, text_start, &mut text_buf);
                    extract_command_extras(
                        strings,
                        "CommonEvents.json",
                        ev_id,
                        0,
                        ci,
                        cmd,
                    );
                }
            }
        }
        flush_dialogue(strings, "CommonEvents.json", ev_id, 0, text_start, &mut text_buf);
    }
}

fn extract_actors(json: &Value, strings: &mut Vec<GameString>) {
    let actors = match json.as_array() {
        Some(a) => a,
        None => return,
    };

    for actor in actors.iter().filter(|a| !a.is_null()) {
        let id = actor.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        for field in ["name", "nickname", "profile"] {
            if let Some(text) = actor.get(field).and_then(|v| v.as_str()) {
                if !text.is_empty() && !text.trim().is_empty() {
                    push_string(strings, format!("Actors.json#{id}/{field}"), text.to_string());
                }
            }
        }
    }
}

fn extract_named_items(fname: &str, json: &Value, strings: &mut Vec<GameString>) {
    let items = match json.as_array() {
        Some(a) => a,
        None => return,
    };

    for item in items.iter().filter(|i| !i.is_null()) {
        let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        for field in [
            "name",
            "description",
            "message1",
            "message2",
            "message3",
            "message4",
        ] {
            if let Some(text) = item.get(field).and_then(|v| v.as_str()) {
                if !text.is_empty() && !text.trim().is_empty() {
                    push_string(strings, format!("{fname}#{id}/{field}"), text.to_string());
                }
            }
        }
    }
}

fn extract_states(json: &Value, strings: &mut Vec<GameString>) {
    let states = match json.as_array() {
        Some(a) => a,
        None => return,
    };

    for state in states.iter().filter(|s| !s.is_null()) {
        let id = state.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        for field in ["name", "message1", "message2", "message3", "message4"] {
            if let Some(text) = state.get(field).and_then(|v| v.as_str()) {
                if !text.is_empty() && !text.trim().is_empty() {
                    push_string(strings, format!("States.json#{id}/{field}"), text.to_string());
                }
            }
        }
    }
}

fn extract_enemies(json: &Value, strings: &mut Vec<GameString>) {
    let enemies = match json.as_array() {
        Some(a) => a,
        None => return,
    };

    for enemy in enemies.iter().filter(|e| !e.is_null()) {
        let id = enemy.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        for field in ["name"] {
            if let Some(text) = enemy.get(field).and_then(|v| v.as_str()) {
                if !text.is_empty() && !text.trim().is_empty() {
                    push_string(strings, format!("Enemies.json#{id}/{field}"), text.to_string());
                }
            }
        }
    }
}

fn extract_system(json: &Value, strings: &mut Vec<GameString>) {
    // Game title
    if let Some(title) = json.get("gameTitle").and_then(|v| v.as_str()) {
        if !title.is_empty() {
            push_string(strings, "System.json#gameTitle".into(), title.to_string());
        }
    }

    // Type names shown in menus and battle.
    for group in [
        "elements",
        "skillTypes",
        "weaponTypes",
        "armorTypes",
        "equipTypes",
    ] {
        if let Some(arr) = json.get(group).and_then(|v| v.as_array()) {
            for (i, item) in arr.iter().enumerate() {
                if let Some(text) = item.as_str() {
                    if !text.is_empty() {
                        push_string(
                            strings,
                            format!("System.json#{group}/{i}"),
                            text.to_string(),
                        );
                    }
                }
            }
        }
    }

    // Terms (messages shown in battle etc.)
    if let Some(terms) = json.get("terms") {
        for (group, val) in terms.as_object().unwrap_or(&serde_json::Map::new()) {
            if let Some(arr) = val.as_array() {
                for (i, item) in arr.iter().enumerate() {
                    if let Some(text) = item.as_str() {
                        if !text.is_empty() {
                            push_string(
                                strings,
                                format!("System.json#terms/{group}/{i}"),
                                text.to_string(),
                            );
                        }
                    }
                }
            } else if let Some(obj) = val.as_object() {
                // e.g. terms.messages.useItem
                for (name, item) in obj {
                    if let Some(text) = item.as_str() {
                        if !text.is_empty() {
                            push_string(
                                strings,
                                format!("System.json#terms/{group}/{name}"),
                                text.to_string(),
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Group strings by their source file prefix (the part before `#`).
pub fn group_by_file(strings: &[GameString]) -> HashMap<String, Vec<usize>> {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, s) in strings.iter().enumerate() {
        let file = s.key.split('#').next().unwrap_or("unknown").to_string();
        groups.entry(file).or_default().push(i);
    }
    groups
}

