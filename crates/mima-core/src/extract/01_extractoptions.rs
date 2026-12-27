/// Options that affect which sources are extracted.
#[derive(Clone, Debug, Default)]
pub struct ExtractOptions {
    /// Also scan hardcoded string literals in `js/plugins/**/*.js`.
    pub translate_plugins: bool,
    /// Apply backup dir; when present, originals are read from it so an
    /// applied (translated) game does not pollute the string table.
    pub backup_dir: Option<PathBuf>,
}

/// Extract all translatable strings from a RPGM MV/MZ game.
pub fn extract_rpgm(root: &Path) -> anyhow::Result<StringTable> {
    extract_rpgm_opts(root, ExtractOptions::default())
}

/// Extract with explicit options (e.g. plugin script literals).
pub fn extract_rpgm_opts(root: &Path, options: ExtractOptions) -> anyhow::Result<StringTable> {
    let data = root.join("data");
    if !data.is_dir() {
        anyhow::bail!("no data/ folder found at {}", data.display());
    }

    let mut strings: Vec<GameString> = Vec::new();
    let mut files_seen: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // Walk data/*.json in deterministic order
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&data)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map_or(false, |e| e == "json"))
        .collect();
    entries.sort();

    for path in &entries {
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        let source_path = original_data_path(root, options.backup_dir.as_deref(), &fname);
        let raw = std::fs::read_to_string(&source_path)?;
        let json: Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let before = strings.len();

        match fname.as_str() {
            f if f.starts_with("Map") && f.ends_with(".json") => {
                extract_map(&fname, &json, &mut strings);
            }
            "CommonEvents.json" => {
                extract_common_events(&json, &mut strings);
            }
            "Actors.json" => {
                extract_actors(&json, &mut strings);
            }
            "Classes.json" | "Items.json" | "Skills.json" | "Weapons.json"
            | "Armors.json" => {
                extract_named_items(&fname, &json, &mut strings);
            }
            "States.json" => {
                extract_states(&json, &mut strings);
            }
            "Enemies.json" => {
                extract_enemies(&json, &mut strings);
            }
            "System.json" => {
                extract_system(&json, &mut strings);
            }
            "Troops.json" => {
                extract_troops(&json, &mut strings);
            }
            _ => {}
        }

        // Generic JSON-pointer pass: names, extra command parameters and
        // custom data files the typed extractors do not know about. Known
        // fields are skipped so nothing is extracted twice.
        // Tileset/animation names are editor labels, not in-game text.
        if fname != "Tilesets.json" && fname != "Animations.json" {
            let mut skips: Vec<String> = Vec::new();
            add_known_field_skips(&fname, &json, &mut skips);
            add_command_skips(&fname, &json, &mut skips);
            harvest_generic(&fname, &json, "", &skips, &mut seen, &mut strings);
        }

        if strings.len() > before {
            files_seen.push(fname);
        }
    }

    let backup = options.backup_dir.as_deref();
    // Plugin parameters (in-game text stored in js/plugins.js).
    collect_plugin_params(root, backup, &mut strings);

    // Hardcoded strings inside plugin scripts (opt-in).
    if options.translate_plugins {
        collect_plugin_literals(root, backup, &mut strings);
    }

    // Plain-text bookshelf / library documents, one string per line.
    collect_bookshelf(root, backup, &mut strings);


    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        engine: "RPG Maker MV/MZ".into(),
        language: "en".into(),
        encryption: None,
        strings,
    })
}

/// True when the text contains Japanese/CJK characters worth translating.
fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        let o = c as u32;
        (0x3040..=0x30FF).contains(&o)      // kana
            || (0x3400..=0x9FFF).contains(&o) // ideographs
            || (0xF900..=0xFAFF).contains(&o)
            || (0xFF66..=0xFF9D).contains(&o) // half-width kana
    })
}

/// A `<namePop:...>` tag found in a note or annotation command. The plugin
/// reads the first space-separated token as the floating label and treats the
/// remaining tokens as numeric/color arguments, so only `name_start..name_end`
/// is translatable.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NamePopSpan {
    pub value_start: usize,
    pub name_end: usize,
}

/// Find all `<namePop:...>` tags, case-insensitively.
pub(crate) fn name_pop_tags(text: &str) -> Vec<NamePopSpan> {
    let lower = text.to_ascii_lowercase();
    let needle = "<namepop:";
    let mut from = 0usize;
    let mut out = Vec::new();
    while let Some(relative) = lower[from..].find(needle) {
        let value_start = from + relative + needle.len();
        let Some(close) = text[value_start..].find('>') else {
            break;
        };
        let value_end = value_start + close;
        let value = &text[value_start..value_end];
        let name_end = value
            .find(' ')
            .map(|space| value_start + space)
            .unwrap_or(value_end);
        out.push(NamePopSpan {
            value_start,
            name_end,
        });
        from = value_end + 1;
    }
    out
}

fn push_name_pop_tags(out: &mut Vec<GameString>, key_prefix: &str, text: &str) {
    for (index, tag) in name_pop_tags(text).into_iter().enumerate() {
        let name = &text[tag.value_start..tag.name_end];
        if !name.trim().is_empty() && has_cjk(name) && !looks_like_path(name) {
            push_string(out, format!("{key_prefix}{index}"), name.to_string());
        }
    }
}

/// Harvest CJK strings from any data JSON by JSON pointer. This catches
/// fields the typed extractors do not know about: event/map names, command
/// parameters, custom data files, etc.
fn harvest_generic(
    fname: &str,
    value: &Value,
    pointer: &str,
    skips: &[String],
    seen: &mut HashSet<String>,
    out: &mut Vec<GameString>,
) {
    match value {
        Value::Object(map) => {
            // Audio objects: {"name", "volume", "pitch"}. `name` is a file
            // reference, never in-game prose.
            if map.contains_key("volume") && map.contains_key("pitch") {
                return;
            }
            for (key, child) in map {
                // Notes/scripts are plugin metadata or code, not prose.
                if key == "note" || key == "script" {
                    continue;
                }
                // Resource filenames: translating them would break lookups.
                if is_resource_key(key) {
                    continue;
                }
                let mut child_pointer = String::with_capacity(pointer.len() + key.len() + 1);
                child_pointer.push_str(pointer);
                child_pointer.push('/');
                for c in key.chars() {
                    match c {
                        '~' => child_pointer.push_str("~0"),
                        '/' => child_pointer.push_str("~1"),
                        c => child_pointer.push(c),
                    }
                }
                if !is_skipped(&child_pointer, skips) {
                    harvest_generic(fname, child, &child_pointer, skips, seen, out);
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let child_pointer = format!("{pointer}/{index}");
                if !is_skipped(&child_pointer, skips) {
                    harvest_generic(fname, item, &child_pointer, skips, seen, out);
                }
            }
        }
        Value::String(text) => {
            if !has_cjk(text)
                || text.trim().is_empty()
                || text.chars().count() > 2000
                || looks_like_path(text)
            {
                return;
            }
            let key = format!("{fname}#{pointer}");
            if seen.insert(key.clone()) {
                let keep = crate::guard::rpgm_keep_tokens(&key, text);
                out.push(GameString {
                    key,
                    source: text.clone(),
                    translation: None,
                    origin: Origin::None,
                    keep,
                    problems: Vec::new(),
                    speaker: None,
                });
            }
        }
        _ => {}
    }
}

/// Object keys whose values are resource filenames, not in-game prose.
fn is_resource_key(key: &str) -> bool {
    matches!(
        key,
        "characterName"
            | "faceName"
            | "battlerName"
            | "parallaxName"
            | "title1Name"
            | "title2Name"
            | "battleback1Name"
            | "battleback2Name"
            | "animation1Name"
            | "animation2Name"
    )
}

/// Prefix matching with a path boundary, so `/parameters/1` does not match
/// `/parameters/10`.
fn is_skipped(pointer: &str, skips: &[String]) -> bool {
    skips.iter().any(|skip| {
        pointer == skip
            || (pointer.starts_with(skip.as_str())
                && pointer.as_bytes().get(skip.len()) == Some(&b'/'))
    })
}

fn add_record_skips(json: &Value, fields: &[&str], skips: &mut Vec<String>) {
    let Some(items) = json.as_array() else {
        return;
    };
    for (index, item) in items.iter().enumerate() {
        if item.is_null() {
            continue;
        }
        for field in fields {
            skips.push(format!("/{index}/{field}"));
        }
    }
}

fn add_command_skips(fname: &str, json: &Value, skips: &mut Vec<String>) {
    let mut add_list = |base: &str, list: &Value| {
        let Some(items) = list.as_array() else {
            return;
        };
        for (index, command) in items.iter().enumerate() {
            let Some(code) = command.get("code").and_then(Value::as_i64) else {
                continue;
            };
            let prefix = format!("{base}/{index}");
            match code {
                // Covered by the typed dialogue/choice/speaker/plugin passes.
                401 => skips.push(format!("{prefix}/parameters/0")),
                // Choices are read from 402 branches so the editor copy and
                // the 102 array stay one string.
                102 | 402 => skips.push(format!("{prefix}/parameters")),
                101 => skips.push(format!("{prefix}/parameters/4")),
                357 => skips.push(format!("{prefix}/parameters")),
                // Resource references and script-only commands.
                205 | 231 | 261 | 283 | 284 | 285 => {
                    skips.push(format!("{prefix}/parameters"))
                }
                322 | 323 => skips.push(format!("{prefix}/parameters")),
                // MV plugin commands carry code in parameter 0.
                356 => skips.push(format!("{prefix}/parameters")),
                // Labels and script conditions are code, not prose.
                111 | 118 | 657 => skips.push(format!("{prefix}/parameters")),
                108 | 408 | 355 | 655 => skips.push(format!("{prefix}/parameters")),
                _ => {}
            }
        }
    };

    if fname.starts_with("Map") {
        if let Some(events) = json.get("events").and_then(Value::as_array) {
            for (event_index, event) in events.iter().enumerate() {
                let Some(pages) = event.get("pages").and_then(Value::as_array) else {
                    continue;
                };
                for (page_index, page) in pages.iter().enumerate() {
                    if let Some(list) = page.get("list") {
                        add_list(
                            &format!("/events/{event_index}/pages/{page_index}/list"),
                            list,
                        );
                    }
                }
            }
        }
    } else if fname == "CommonEvents.json" {
        if let Some(events) = json.as_array() {
            for (event_index, event) in events.iter().enumerate() {
                if let Some(list) = event.get("list") {
                    add_list(&format!("/{event_index}/list"), list);
                }
            }
        }
    } else if fname == "Troops.json" {
        if let Some(troops) = json.as_array() {
            for (troop_index, troop) in troops.iter().enumerate() {
                let Some(pages) = troop.get("pages").and_then(Value::as_array) else {
                    continue;
                };
                for (page_index, page) in pages.iter().enumerate() {
                    if let Some(list) = page.get("list") {
                        add_list(
                            &format!("/{troop_index}/pages/{page_index}/list"),
                            list,
                        );
                    }
                }
            }
        }
    }
}

