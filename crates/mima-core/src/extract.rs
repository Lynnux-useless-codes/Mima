//! RPGM MV/MZ string extraction.
//! Walks data/*.json, pulls every translatable string with its key,
//! groups them by source file, computes keep-codes from control codes.

use crate::model::{GameString, StringTable, Origin};
use crate::guard::code_tokens;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Options that affect which sources are extracted.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExtractOptions {
    /// Also scan hardcoded string literals in `js/plugins/**/*.js`.
    pub translate_plugins: bool,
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
        let raw = std::fs::read_to_string(path)?;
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

    // Plugin parameters (in-game text stored in js/plugins.js).
    collect_plugin_params(root, &mut strings);

    // Hardcoded strings inside plugin scripts (opt-in).
    if options.translate_plugins {
        collect_plugin_literals(root, &mut strings);
    }

    // Plain-text bookshelf / library documents, one string per line.
    collect_bookshelf(root, &mut strings);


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

fn add_known_field_skips(fname: &str, json: &Value, skips: &mut Vec<String>) {
    match fname {
        "Actors.json" => add_record_skips(json, &["name", "nickname", "profile"], skips),
        "Classes.json" | "Items.json" | "Skills.json" | "Weapons.json"
        | "Armors.json" => add_record_skips(
            json,
            &["name", "description", "message1", "message2", "message3", "message4"],
            skips,
        ),
        "States.json" => add_record_skips(
            json,
            &["name", "message1", "message2", "message3", "message4"],
            skips,
        ),
        "Enemies.json" => add_record_skips(json, &["name"], skips),
        "System.json" => {
            for field in [
                "gameTitle",
                "elements",
                "skillTypes",
                "weaponTypes",
                "armorTypes",
                "equipTypes",
                "terms",
                // Editor-only labels.
                "switches",
                "variables",
            ] {
                skips.push(format!("/{field}"));
            }
        }
        f if f.starts_with("Map") && f.ends_with(".json") => {
            skips.push("/displayName".into());
        }
        _ => {}
    }
}

/// Collect `bookshelf/**.txt` line by line (library / lore books).
fn collect_bookshelf(root: &Path, strings: &mut Vec<GameString>) {
    let shelf = root.join("bookshelf");
    if !shelf.is_dir() {
        return;
    }
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(root, &path, files);
            } else if path
                .extension()
                .map(|x| x == "txt" || x == "md")
                .unwrap_or(false)
            {
                files.push(path);
            }
        }
    }

    let mut files = Vec::new();
    walk(root, &shelf, &mut files);
    files.sort();

    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || !has_cjk(trimmed) {
                continue;
            }
            push_string(
                strings,
                format!("{rel}#L{i}"),
                line.to_string(),
            );
        }
    }
}

/// Escape one key segment for the `~`-separated plugin-arg key format.
fn escape_segment(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

/// Walk a plugin-command argument value, pushing translatable strings.
/// Nested JSON stored inside a string argument is walked recursively.
fn collect_arg_value(
    prefix: &str,
    value: &Value,
    depth: usize,
    out: &mut Vec<GameString>,
) {
    match value {
        Value::String(text) => {
            let trimmed = text.trim_start();
            if depth < 6
                && text.len() <= 200_000
                && (trimmed.starts_with('{') || trimmed.starts_with('['))
            {
                if let Ok(nested) = serde_json::from_str::<Value>(text) {
                    collect_arg_value(prefix, &nested, depth + 1, out);
                    return;
                }
            }
            if has_cjk(text) && !looks_like_path(text) && !text.trim().is_empty() {
                push_string(out, prefix.to_string(), text.clone());
            }
        }
        Value::Object(map) => {
            for (key, v) in map {
                let p = format!("{prefix}~{}", escape_segment(key));
                collect_arg_value(&p, v, depth + 1, out);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                let p = format!("{prefix}~{i}");
                collect_arg_value(&p, v, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// Speakername + plugin-command arguments for one command.
fn extract_command_extras(
    strings: &mut Vec<GameString>,
    fname: &str,
    ev_id: u64,
    page: usize,
    ci: usize,
    cmd: &Value,
) {
    let Some(params) = cmd.get("parameters").and_then(|v| v.as_array()) else {
        return;
    };
    let code = cmd.get("code").and_then(|v| v.as_i64()).unwrap_or(0);

    // MZ show-text: parameters[4] is the speaker name shown in the window.
    if code == 101 {
        if let Some(name) = params.get(4).and_then(|v| v.as_str()) {
            if has_cjk(name) && !name.trim().is_empty() {
                push_string(
                    strings,
                    format!("{fname}#e{ev_id}/p{page}/n{ci}"),
                    name.to_string(),
                );
            }
        }
    }

    // Annotation commands can carry the same runtime tag as an event note.
    if code == 108 {
        if let Some(text) = params.first().and_then(Value::as_str) {
            push_name_pop_tags(
                strings,
                &format!("{fname}#e{ev_id}/p{page}/t{ci}/namePop"),
                text,
            );
        }
    }

    // MZ plugin command: parameters[3] is an object of string arguments.
    if code == 357 {
        if let Some(args) = params.get(3).and_then(|v| v.as_object()) {
            for (key, value) in args {
                let prefix = format!(
                    "{fname}#e{ev_id}/p{page}/a{ci}~{}",
                    escape_segment(key)
                );
                collect_arg_value(&prefix, value, 0, strings);
            }
        }
    }
}

/// Reject parameter values that look like resource paths or code, not prose.
fn looks_like_path(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    const MARKERS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".webp", ".ogg", ".m4a", ".wav", ".mp3",
        ".json", ".js", ".wav", "img/", "audio/", "pictures/", "facesets/",
        "characters/", "sv_actors/", "tilesets/", "animations/", "http://",
        "https://",
    ];
    let lower = t.to_lowercase();
    MARKERS.iter().any(|m| lower.contains(m))
}

/// Plugin struct fields that hold resource filenames, not display text.
/// Translating these makes plugins request `img/...` or `audio/...` files
/// that do not exist, so they must never be extracted or written back.
pub(crate) fn is_resource_param_field(field: &str) -> bool {
    let lower = field.to_lowercase();
    matches!(
        lower.as_str(),
        "imagename"
            | "filename"
            | "picturename"
            | "charactername"
            | "facename"
            | "battlername"
            | "parallaxname"
            | "tilesetname"
            | "animationname"
            | "animation1name"
            | "animation2name"
            | "bgmname"
            | "bgsname"
            | "sename"
            | "mename"
            | "moviename"
            | "videoname"
            | "assetname"
            | "splashname"
    )
}

/// Filenames (without extension) of real image/audio resources. Used to
/// reject plugin parameter values that are resource names even when the
/// field is not in the list above.
fn resource_stems(root: &Path) -> HashSet<String> {
    let mut stems = HashSet::new();
    for dir in ["img", "audio", "www/img", "www/audio"] {
        let dir = root.join(dir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut stack: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    stack.extend(entries.flatten().map(|e| e.path()));
                }
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                // XLibrary sometimes renames `.png` to `.png_`; strip both.
                let stem = stem.strip_suffix('_').unwrap_or(stem);
                if !stem.trim().is_empty() {
                    stems.insert(stem.to_lowercase());
                }
            }
        }
    }
    stems
}

/// Collect translatable strings from plugin parameters in `js/plugins.js`.
fn collect_plugin_params(root: &Path, strings: &mut Vec<GameString>) {
    let resources = resource_stems(root);
    let path = root.join("js").join("plugins.js");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Some(start) = text.find('[') else { return };
    let Some(end) = text.rfind(']') else { return };
    let Ok(array) = serde_json::from_str::<Value>(&text[start..=end]) else {
        return;
    };
    let Some(plugins) = array.as_array() else { return };

    fn harvest(
        pi: usize,
        param: &str,
        pointer: &str,
        text: &str,
        resources: &HashSet<String>,
        out: &mut Vec<GameString>,
    ) {
        if !has_cjk(text)
            || looks_like_path(text)
            || text.chars().count() > 500
            || text.trim().is_empty()
        {
            return;
        }
        // A value matching a real image/audio filename is a resource name,
        // never prose — even if the field name did not give it away.
        if resources.contains(&text.trim().to_lowercase()) {
            return;
        }
        // Also reject known resource fields anywhere in the pointer.
        if pointer.split('/').any(|seg| {
            let seg = seg.strip_prefix('~').unwrap_or(seg);
            is_resource_param_field(seg)
        }) {
            return;
        }
        let key = if pointer.is_empty() {
            format!("js/plugins.js#p{pi}/{param}")
        } else {
            format!("js/plugins.js#p{pi}/{param}{pointer}")
        };
        let keep = crate::guard::rpgm_keep_tokens(&key, text);
        out.push(GameString {
            key,
            source: text.to_string(),
            translation: None,
            origin: Origin::None,
            keep,
            problems: Vec::new(),
        });
    }

    fn walk(
        pi: usize,
        param: &str,
        value: &Value,
        pointer: &mut String,
        depth: usize,
        resources: &HashSet<String>,
        out: &mut Vec<GameString>,
    ) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    if is_resource_param_field(k) {
                        continue;
                    }
                    let len = pointer.len();
                    pointer.push('/');
                    for c in k.chars() {
                        match c {
                            '~' => pointer.push_str("~0"),
                            '/' => pointer.push_str("~1"),
                            c => pointer.push(c),
                        }
                    }
                    walk(pi, param, v, pointer, depth, resources, out);
                    pointer.truncate(len);
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    let len = pointer.len();
                    pointer.push('/');
                    pointer.push_str(&i.to_string());
                    walk(pi, param, v, pointer, depth, resources, out);
                    pointer.truncate(len);
                }
            }
            Value::String(t) => {
                let trimmed = t.trim_start();
                // Some plugin parameters store JSON inside JSON strings.
                if depth < 6
                    && t.len() <= 200_000
                    && (trimmed.starts_with('{') || trimmed.starts_with('['))
                {
                    if let Ok(nested) = serde_json::from_str::<Value>(t) {
                        walk(pi, param, &nested, pointer, depth + 1, resources, out);
                        return;
                    }
                }
                harvest(pi, param, pointer, t, resources, out);
            }
            _ => {}
        }
    }

    for (pi, plugin) in plugins.iter().enumerate() {
        let Some(params) = plugin.get("parameters").and_then(|p| p.as_object()) else {
            continue;
        };
        for (param, value) in params {
            let Some(raw) = value.as_str() else { continue };
            match serde_json::from_str::<Value>(raw) {
                Ok(nested) => {
                    let mut pointer = String::new();
                    walk(pi, param, &nested, &mut pointer, 0, &resources, strings);
                }
                Err(_) => harvest(pi, param, "", raw, &resources, strings),
            }
        }
    }
}

/// Recursively collect `.js` files below `js/plugins`, returning paths
/// relative to that folder with `/` separators so plugin loaders that keep
/// subfolders (e.g. `option/GameOptions.js`) are covered too.
fn collect_plugin_js_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file()
                && path.extension().map(|x| x == "js").unwrap_or(false)
            {
                if let Ok(rel) = path.strip_prefix(dir) {
                    files.push((
                        rel.to_string_lossy().replace('\\', "/"),
                        path,
                    ));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// Collect Japanese string literals from `js/plugins/**/*.js` files.
/// Keys are `js/plugins/<relative-file>#<byte-offset>` so applying can reopen
/// the exact literal. Comments and regex text are skipped; template literals
/// are included with their `${...}` expressions preserved as keep tokens.
fn collect_plugin_literals(root: &Path, strings: &mut Vec<GameString>) {
    let dir = root.join("js").join("plugins");
    if !dir.is_dir() {
        return;
    }
    for (rel, path) in collect_plugin_js_files(&dir) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for literal in crate::jsstr::literals(&text) {
            let value = literal.value;
            if !has_cjk(&value) || looks_like_path(&value) || value.trim().is_empty() {
                continue;
            }
            push_string(
                strings,
                format!("js/plugins/{rel}#{}", literal.offset),
                value.clone(),
            );
        }
    }
}

fn push_string(strings: &mut Vec<GameString>, key: String, source: String) {
    if source.trim().is_empty() {
        return;
    }
    // skip pure numeric / single-char strings
    if source.len() < 2 {
        return;
    }
    let keep = crate::guard::rpgm_keep_tokens(&key, &source);
    strings.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep,
        problems: Vec::new(),
    });
}

fn extract_map(fname: &str, json: &Value, strings: &mut Vec<GameString>) {
    let events = match json.get("events").and_then(|v| v.as_array()) {
        Some(e) => e,
        None => return,
    };

    // Display name
    if let Some(name) = json.get("displayName").and_then(|v| v.as_str()) {
        if !name.is_empty() {
            push_string(strings, format!("{fname}#displayName"), name.to_string());
        }
    }

    for ev in events.iter().filter(|e| !e.is_null()) {
        let ev_id = ev.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        if let Some(note) = ev.get("note").and_then(Value::as_str) {
            push_name_pop_tags(
                strings,
                &format!("{fname}#e{ev_id}/namePop"),
                note,
            );
        }
        let pages = match ev.get("pages").and_then(|v| v.as_array()) {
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
                        // dialogue line — accumulate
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
                        // flush any accumulated dialogue first
                        flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
                        // choice option
                        if let Some(text) = choice_text(list, ci, cmd) {
                            push_string(
                                strings,
                                format!("{fname}#e{ev_id}/p{pi}/c{ci}"),
                                text,
                            );
                        }
                    }
                    _ => {
                        flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
                        extract_command_extras(strings, fname, ev_id, pi, ci, cmd);
                    }
                }
            }
            flush_dialogue(strings, fname, ev_id, pi, text_start, &mut text_buf);
        }
    }
}

/// Text of one 402 choice branch. Prefer parameter 1 (editor copy); fall
/// back to the choices array of the nearest preceding 102 command.
fn choice_text(list: &[Value], ci: usize, cmd: &Value) -> Option<String> {
    let params = cmd.get("parameters").and_then(Value::as_array)?;
    if let Some(text) = params.get(1).and_then(Value::as_str) {
        if !text.trim().is_empty() {
            return Some(text.to_string());
        }
    }
    let index = params.first().and_then(Value::as_u64)? as usize;
    let show = list[..ci]
        .iter()
        .rev()
        .filter(|c| c.get("code").and_then(Value::as_i64) == Some(102))
        .find(|c| same_indent(c, cmd))
        .or_else(|| {
            list[..ci]
                .iter()
                .rev()
                .find(|c| c.get("code").and_then(Value::as_i64) == Some(102))
        })?;
    let choices = show.get("parameters")?.as_array()?.first()?.as_array()?;
    let text = choices.get(index)?.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// Commands at the same indent belong to the same branch level.
fn same_indent(candidate: &Value, cmd: &Value) -> bool {
    match (
        candidate.get("indent").and_then(Value::as_i64),
        cmd.get("indent").and_then(Value::as_i64),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn flush_dialogue(
    strings: &mut Vec<GameString>,
    fname: &str,
    ev_id: u64,
    pi: usize,
    start: usize,
    buf: &mut Vec<String>,
) {
    if buf.is_empty() {
        return;
    }
    let joined = buf.join("\n");
    push_string(strings, format!("{fname}#e{ev_id}/p{pi}/i{start}"), joined);
    buf.clear();
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mima-extract-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn write_data(root: &Path, name: &str, value: &Value) {
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(name), serde_json::to_vec_pretty(value).unwrap()).unwrap();
    }

    #[test]
    fn plugin_literals_are_opt_in() {
        let root = temp_root("plugin-literals");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("js").join("plugins")).unwrap();
        std::fs::write(
            root.join("js").join("plugins").join("UI.js"),
            "// \"コメント\"\nvar a = \"はい\";\nvar b = `テンプレート`;\nvar c = \"img/pic.png\";\nvar d = 'いいえ';\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("js").join("plugins").join("option")).unwrap();
        std::fs::write(
            root.join("js").join("plugins").join("option").join("GameOptions.js"),
            "this.addCommand('タイトルへ', 'goto_title');\nthis.addCommand('やめる', 'close_options');\nconst msg = `習得した${this._tab.name}スキルはありません`;\n",
        )
        .unwrap();

        let off = extract_rpgm(&root).unwrap();
        assert!(!off.strings.iter().any(|s| s.key.starts_with("js/plugins/")));

        let on = extract_rpgm_opts(
            &root,
            ExtractOptions {
                translate_plugins: true,
            },
        )
        .unwrap();
        let keys: Vec<&str> = on
            .strings
            .iter()
            .filter(|s| s.key.starts_with("js/plugins/"))
            .map(|s| s.key.as_str())
            .collect();
        assert_eq!(keys.len(), 6);
        assert!(keys.iter().any(|k| k.starts_with("js/plugins/UI.js#")));
        assert!(keys
            .iter()
            .any(|k| k.starts_with("js/plugins/option/GameOptions.js#")));
        let sources: Vec<&str> = on.strings.iter().map(|s| s.source.as_str()).collect();
        assert!(sources.contains(&"はい"));
        assert!(sources.contains(&"いいえ"));
        assert!(sources.contains(&"テンプレート"));
        assert!(sources.contains(&"タイトルへ"));
        assert!(sources.contains(&"やめる"));
        let template_source = "習得した${this._tab.name}スキルはありません";
        assert!(sources.contains(&template_source));
        let template_string = on
            .strings
            .iter()
            .find(|s| s.source == template_source)
            .unwrap();
        assert!(template_string
            .keep
            .contains(&"${this._tab.name}".to_string()));
        assert!(!sources.iter().any(|s| s.contains("コメント")));
        assert!(!sources.iter().any(|s| s.contains("img/pic.png")));
    }

    #[test]
    fn choice_markup_is_kept_as_protected_tokens() {
        let root = temp_root("choice-markup");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [
                    null,
                    {
                        "id": 1,
                        "pages": [{
                            "list": [
                                {"code": 102, "parameters": [["技を教えてもらう<習得可:ドナ>", "ナデーロ<NEW:ドナ:ナデーロ> if(s[451])"], 0, 0, 2, 0]},
                                {"code": 402, "parameters": [0, "技を教えてもらう<習得可:ドナ>"]},
                                {"code": 402, "parameters": [1, "ナデーロ<NEW:ドナ:ナデーロ> if(s[451])"]}
                            ]
                        }]
                    }
                ]
            }),
        );
        let table = extract_rpgm(&root).unwrap();
        let first = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/c1")
            .unwrap();
        assert!(first.keep.iter().any(|k| k == "<習得可:ドナ>"));
        let second = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/c2")
            .unwrap();
        assert!(second.keep.iter().any(|k| k == "<NEW:ドナ:ナデーロ>"));
        assert!(second.keep.iter().any(|k| k == "if(s[451])"));
    }

    #[test]
    fn choice_text_falls_back_to_102_array() {
        let list = vec![
            serde_json::json!({"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]}),
            serde_json::json!({"code": 402, "parameters": [1]}),
        ];
        assert_eq!(choice_text(&list, 1, &list[1]).as_deref(), Some("いいえ"));
    }

    #[test]
    fn harvests_names_and_unknown_fields_once() {
        let root = temp_root("generic");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "displayName": "街",
                "events": [
                    null,
                    {
                        "id": 1,
                        "name": "宿屋の主人",
                        "note": "<メモ:翻訳しない>",
                        "pages": [{
                            "image": {"characterName": "アクター1", "direction": 2},
                            "list": [
                                {"code": 101, "parameters": ["", 0, 0, 2, "店主"]},
                                {"code": 401, "parameters": ["いらっしゃいませ"]},
                                {"code": 401, "parameters": ["宿泊しますか？"]},
                                {"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]},
                                {"code": 402, "parameters": [0, "はい"]},
                                {"code": 402, "parameters": [1, "いいえ"]},
                                {"code": 231, "parameters": [1, "てんこ敬礼　着衣", 0, 0, 0, 100, 100, 255, 0]},
                                {"code": 320, "parameters": ["アリス"]},
                                {"code": 0, "parameters": []}
                            ]
                        }]
                    }
                ]
            }),
        );
        write_data(
            &root,
            "Actors.json",
            &serde_json::json!([null, {
                "id": 1,
                "name": "アリス",
                "battlerName": "アクター1",
                "note": "<職業:魔法使い>"
            }]),
        );

        let table = extract_rpgm(&root).unwrap();
        let keys: Vec<&str> = table.strings.iter().map(|s| s.key.as_str()).collect();
        let sources: Vec<&str> = table.strings.iter().map(|s| s.source.as_str()).collect();

        // Generic coverage: event name, choice list, change-name command.
        assert!(keys.contains(&"Map001.json#/events/1/name"));
        assert!(!keys.iter().any(|k| k.contains("/list/3/parameters")));
        assert!(keys.contains(&"Map001.json#/events/1/pages/0/list/7/parameters/0"));
        // Typed coverage still present and not duplicated.
        assert!(keys.contains(&"Map001.json#displayName"));
        assert!(keys.contains(&"Map001.json#e1/p0/i1"));
        assert!(keys.contains(&"Map001.json#e1/p0/n0"));
        assert!(keys.contains(&"Map001.json#e1/p0/c4"));
        assert!(keys.contains(&"Map001.json#e1/p0/c5"));
        assert_eq!(sources.iter().filter(|s| **s == "はい").count(), 1);
        assert!(keys.contains(&"Actors.json#1/name"));
        let dialogue = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/i1")
            .unwrap();
        assert!(dialogue.source.starts_with("いらっしゃいませ"));
        assert_eq!(
            table
                .strings
                .iter()
                .filter(|s| s.source.contains("いらっしゃいませ"))
                .count(),
            1
        );
        // Notes and resource filenames are not prose.
        assert!(!sources.iter().any(|s| s.contains("メモ")));
        assert!(!sources.iter().any(|s| s.contains("翻訳しない")));
        assert!(!sources.iter().any(|s| *s == "アクター1"));
        assert!(!sources.iter().any(|s| s.contains("てんこ敬礼")));
    }

    #[test]
    fn extracts_runtime_name_pop_tags_from_notes_and_annotations() {
        let root = temp_root("namepop");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [null, {
                    "id": 1,
                    "name": "EV002",
                    "note": "<namePop:ウィドウ　敗北フェラ 12>",
                    "pages": [{
                        "list": [
                            {"code": 108, "parameters": ["<namePop:レミィ　乱交 -48 blue>"]},
                            {"code": 0, "parameters": []}
                        ]
                    }]
                }]
            }),
        );

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert_eq!(
            by_key.get("Map001.json#e1/namePop0").copied(),
            Some("ウィドウ　敗北フェラ")
        );
        assert_eq!(
            by_key.get("Map001.json#e1/p0/t0/namePop0").copied(),
            Some("レミィ　乱交")
        );
        assert!(!by_key.values().any(|s| s.contains("namePop")));
        assert!(!by_key.values().any(|s| s.contains("blue")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_plugin_command_choices_from_nested_json_strings() {
        let root = temp_root("plugin-choices");
        let choices = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": choices, "maxCols": "1"}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert_eq!(
            by_key.get("Map001.json#e1/p0/a0~choices~0~label").copied(),
            Some("次のフェーズに進む")
        );
        assert!(!by_key.values().any(|s| s.contains("switchId")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_plugin_resource_names() {
        let root = temp_root("plugin-resource-names");
        write_data(
            &root,
            "System.json",
            &serde_json::json!({"gameTitle": "テスト"}),
        );
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::create_dir_all(root.join("img/pictures")).unwrap();
        std::fs::write(root.join("img/pictures/魔王姉　立ち絵6.png"), b"x").unwrap();
        let sp = serde_json::json!([{
            "id": "1",
            "imageName": "魔王姉　立ち絵6",
            "note": "表示するセリフ"
        }]);
        let plugins = serde_json::json!([{
            "name": "Standing",
            "status": true,
            "description": "",
            "parameters": { "sPictures": serde_json::to_string(&sp).unwrap() }
        }]);
        let plugins_js = format!("var $plugins = {};\n", serde_json::to_string(&plugins).unwrap());
        std::fs::write(root.join("js/plugins.js"), plugins_js).unwrap();

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert!(
            !by_key.values().any(|s| s.contains("魔王姉")),
            "imageName must not be extracted: {by_key:?}"
        );
        assert_eq!(
            by_key.get("js/plugins.js#p0/sPictures/0/note").copied(),
            Some("表示するセリフ")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
