//! MCP tool definitions and implementations.

use crate::store::{self, LoadedTable, DEFAULT_LIMIT, MAX_LIMIT};
use mima_core::model::{GameString, Origin, StringTable};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ─── Tool catalogue ──────────────────────────────────────────────────────

const PROJECT_ARG: &str = "Project id, exact name, exact path, or a unique substring. \
     Optional when Mima knows exactly one project.";

pub fn definitions() -> Value {
    let mut defs = json!([
        {
            "name": "list_projects",
            "title": "List translation projects",
            "description": "List every project known to Mima with its id, name, engine, game path, \
                            and translation counts. Call this first, then pass a project's id (or \
                            a unique name/path substring) to the other tools. By default counts \
                            come from projects.json (fast); set refresh=true to recount every \
                            project from its extracted strings cache.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "refresh": {
                        "type": "boolean",
                        "default": false,
                        "description": "Recount strings and translations from each strings.jsonl cache."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "create_project",
            "title": "Create or update a translation project",
            "description": "Register a local RPG Maker MV/MZ, KiriKiri or Ren'Py game folder as a Mima project. \
                            For RPG Maker the path may be the game root, its `www`/`Game` folder, \
                            or `www/Game`; KiriKiri games are registered from the folder containing \
                            the `.xp3` archives; Ren'Py games from the folder containing `game/`. \
                            By default this also extracts the game's strings \
                            into the project cache so the translate tools work immediately (large \
                            games can take a while). Calling it again for the same folder keeps \
                            its id and existing translations and can update settings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute path to the game folder."
                    },
                    "name": {
                        "type": "string",
                        "description": "Display name. Defaults to the game folder name."
                    },
                    "source_language": {
                        "type": "string",
                        "description": "Source language override. Omit to use the app default."
                    },
                    "target_language": {
                        "type": "string",
                        "description": "Target language override. Omit to use the app default."
                    },
                    "style": {
                        "type": "string",
                        "enum": ["default", "faithful", "natural", "localized"],
                        "default": "default",
                        "description": "Tone/style preset. `default` follows the app default."
                    },
                    "translate_plugins": {
                        "type": "boolean",
                        "default": false,
                        "description": "Also extract hardcoded strings from js/plugins/*.js."
                    },
                    "extract": {
                        "type": "boolean",
                        "default": true,
                        "description": "Extract strings into the cache during this call. Set \
                                        false to register the project only (build the cache later \
                                        by opening it in Mima)."
                    },
                    "wait_seconds": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 600,
                        "default": 20,
                        "description": "How long to wait for extraction before returning \
                                        status `extracting`. Use 0 to return immediately; the \
                                        cache is still built in the background."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "get_project",
            "title": "Full project translation info",
            "description": "Show complete translation information for one project: string counts, \
                            translated/untranslated totals, percent, character counts, origin \
                            breakdown (machine/edited/adopted), problem tallies, glossary summary, \
                            and a per-file summary table. Use list_files for paginated file stats \
                            and get_file to read the actual strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "include_files": {
                        "type": "boolean",
                        "default": true,
                        "description": "Include the per-file summary array."
                    }
                },
                "required": ["project"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "list_files",
            "title": "Per-file translation stats",
            "description": "List translation statistics for each source file in a project \
                            (Map001.json, CommonEvents.json, System.json, bookshelf/..., \
                            js/plugins.js). Supports pagination and sorting by name, size, or \
                            number of untranslated strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of file rows to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": 100,
                        "description": "Maximum number of file rows to return."
                    },
                    "sort": {
                        "type": "string",
                        "enum": ["name", "untranslated", "size"],
                        "default": "name",
                        "description": "name = alphabetical, untranslated = most pending first, \
                                        size = most strings first."
                    }
                },
                "required": ["project"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "get_file",
            "title": "Read strings from one file",
            "description": "Read the strings of one source file with their translations, origin, \
                            problem flags, and 1-based `line` within the file. Supports pagination, \
                            full-text filtering, and an untranslated-only mode. Also returns that \
                            file's statistics. Use the `line` values with translate_strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "file": {
                        "type": "string",
                        "description": "Source file such as `Map001.json`, `CommonEvents.json`, \
                                        `bookshelf/foo.txt`, or `js/plugins.js`."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of matching strings to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of strings to return."
                    },
                    "untranslated_only": {
                        "type": "boolean",
                        "default": false,
                        "description": "Only return strings with no translation yet."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring to match against the \
                                        source and translation."
                    },
                    "include_keep": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include each string's keep/control-code tokens."
                    }
                },
                "required": ["project", "file"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "search_strings",
            "title": "Search project strings",
            "description": "Search source text and/or translations across a project (optionally \
                            limited to one file). Returns paginated matches with their 1-based \
                            `line` within the file, source, translation, origin, and problems.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "query": {
                        "type": "string",
                        "description": "Case-insensitive substring to search for."
                    },
                    "fields": {
                        "type": "string",
                        "enum": ["both", "source", "translation"],
                        "default": "both",
                        "description": "Which side to search."
                    },
                    "file": {
                        "type": "string",
                        "description": "Optional source file to restrict the search to."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of matches to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of matches to return."
                    },
                    "include_keep": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include keep/control-code tokens."
                    }
                },
                "required": ["project", "query"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "get_glossary",
            "title": "Read project glossary",
            "description": "Read the project's glossary of fixed source→target terms (character \
                            names, locations, items), with optional filtering and pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring to match against \
                                        source or target terms."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of entries to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of entries to return."
                    }
                },
                "required": ["project"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "translate_project",
            "title": "Translate a whole project",
            "description": "Start a background translation of a project using the configured AI \
                            provider (Ollama, OpenCode or Claude), model, prompt, and glossary. By default \
                            only untranslated strings are sent; set only_untranslated=false to \
                            retranslate everything. Returns a job id immediately; poll \
                            translation_status. Only one translation job can run at a time, and \
                            progress is saved after every batch.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "only_untranslated": {
                        "type": "boolean",
                        "default": true,
                        "description": "Skip strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model, such as tone or \
                                        style guidance."
                    }
                },
                "required": ["project"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translate_files",
            "title": "Translate one or more files",
            "description": "Start a background translation of one or more source files in a project \
                            (for example Actors.json, Items.json, System.json). By default only \
                            untranslated strings are sent. Returns a job id; poll \
                            translation_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Source file names such as `Actors.json`, `Map001.json`, or \
                                        `bookshelf/lore.txt`."
                    },
                    "only_untranslated": {
                        "type": "boolean",
                        "default": true,
                        "description": "Skip strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model."
                    }
                },
                "required": ["project", "files"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translate_strings",
            "title": "Translate selected strings in a file",
            "description": "Start a background translation of selected strings in one file. Select \
                            by 1-based line numbers within that file's string list (the `line` \
                            field returned by get_file/search_strings) and/or exact string keys. \
                            Line ranges use the form `\"5-9\"`. Example: file=Actors.json, \
                            lines=[\"5-9\",\"12\"] translates lines 5 through 9 and line 12. \
                            Returns a job id; poll translation_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "file": {
                        "type": "string",
                        "description": "Source file containing the strings, such as `Actors.json`."
                    },
                    "lines": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "1-based line numbers or ranges, e.g. [\"5-9\", \"12\"]."
                    },
                    "keys": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Exact string keys from get_file, as an alternative to lines."
                    },
                    "skip_translated": {
                        "type": "boolean",
                        "default": false,
                        "description": "Skip selected strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model."
                    }
                },
                "required": ["project", "file"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translation_status",
            "title": "Translation job status",
            "description": "Show the current (or most recent) translation job: status, processed and \
                            translated counts, failures, current file, elapsed time, and problems. \
                            Omit `job` to query the current job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job": {
                        "type": "string",
                        "description": "Optional job id returned by a translate_* tool."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "translation_cancel",
            "title": "Cancel a translation job",
            "description": "Ask the current translation job to stop after the in-flight batch. \
                            Already translated strings stay saved.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job": {
                        "type": "string",
                        "description": "Optional job id; the current job is used when omitted."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "get_encryption_info",
            "title": "Inspect game encryption",
            "description": "Report whether a project or game folder uses encryption/obfuscation, \
                            its type, and whether Mima can decrypt it on read and re-encrypt it \
                            on Apply. For KiriKiri lists each root-level XP3 archive with protected \
                            entry/script counts and cipher modes; for RPG Maker reports encrypted \
                            image/audio asset settings. Takes `project` or an explicit `path`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "path": {
                        "type": "string",
                        "description": "Absolute game folder path (alternative to `project`; \
                                        works even before the game is registered)."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "verify_encryption_roundtrip",
            "title": "Verify protected archive round-trip",
            "description": "Read-only verification for KiriKiri Protected XP3 archives: decrypt \
                            every protected entry, re-encode/re-encrypt it in memory, and confirm \
                            the outer payload, ciphertext, Adler-32 and zlib stream match the \
                            original. Optionally restrict to one archive filename. Nothing is \
                            written to disk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "path": {
                        "type": "string",
                        "description": "Absolute game folder path (alternative to `project`)."
                    },
                    "archive": {
                        "type": "string",
                        "description": "Optional root-level archive filename, e.g. `data.xp3`."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }
    ]);
    if let Some(items) = defs.as_array_mut() {
        items.extend(crate::saves::definitions());
    }
    defs
}

// ─── Dispatch ────────────────────────────────────────────────────────────

pub fn call(name: &str, args: &Value) -> Result<Value, String> {
    let empty = json!({});
    let args = if args.is_null() { &empty } else { args };
    if !args.is_object() {
        return Err("arguments must be a JSON object".into());
    }

    match name {
        "list_projects" => list_projects(args),
        "create_project" => create_project(args),
        "get_project" => get_project(args),
        "list_files" => list_files(args),
        "get_file" => get_file(args),
        "search_strings" => search_strings(args),
        "get_glossary" => get_glossary(args),
        "translate_project" => translate_project(args),
        "translate_files" => translate_files(args),
        "translate_strings" => translate_strings(args),
        "translation_status" => translation_status(args),
        "translation_cancel" => translation_cancel(args),
        "get_encryption_info" => get_encryption_info(args),
        "verify_encryption_roundtrip" => verify_encryption_roundtrip(args),
        other => {
            if let Some(result) = crate::saves::call(other, args) {
                result
            } else {
                Err(format!(
                    "unknown tool `{other}`; available tools: list_projects, create_project, \
                     get_project, list_files, get_file, search_strings, get_glossary, \
                     translate_project, translate_files, translate_strings, translation_status, \
                     translation_cancel, get_encryption_info, verify_encryption_roundtrip, \
                     load_save, get_save_info, list_save_fields, get_save_field, \
                     set_save_values, write_save, discard_save_changes"
                ))
            }
        }
    }
}

// ─── Argument helpers ────────────────────────────────────────────────────

fn str_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    str_arg(args, key)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("`{key}` is required and must be a non-empty string"))
}

fn bool_arg(args: &Value, key: &str, default: bool) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}` must be a boolean")),
    }
}

fn usize_arg(
    args: &Value,
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, String> {
    let value = match args.get(key) {
        None | Some(Value::Null) => return Ok(default),
        Some(Value::Number(n)) => n
            .as_u64()
            .ok_or_else(|| format!("`{key}` must be a non-negative integer"))?
            as usize,
        Some(_) => return Err(format!("`{key}` must be a non-negative integer")),
    };
    if value < min {
        return Err(format!("`{key}` must be at least {min}"));
    }
    if value > max {
        return Err(format!("`{key}` must be at most {max}"));
    }
    Ok(value)
}

fn pagination(args: &Value) -> Result<(usize, usize), String> {
    let offset = usize_arg(args, "offset", 0, 0, usize::MAX)?;
    let limit = usize_arg(args, "limit", DEFAULT_LIMIT, 1, MAX_LIMIT)?;
    Ok((offset, limit))
}

fn string_array_arg(args: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(text) => out.push(text.clone()),
                    _ => return Err(format!("`{key}` must be an array of strings")),
                }
            }
            Ok(Some(out))
        }
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

/// Parse `lines: ["5-9", "12"]` (numbers are accepted too).
fn line_ranges_arg(args: &Value, key: &str) -> Result<Vec<(usize, usize)>, String> {
    let Some(items) = args.get(key).and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let spec = match item {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return Err(format!("`{key}` entries must be line numbers or ranges")),
        };
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        let (from, to) = if let Some((from, to)) = spec.split_once(" to ") {
            (from.trim(), to.trim())
        } else if let Some((from, to)) = spec.split_once("..") {
            (from.trim(), to.trim())
        } else if let Some((from, to)) = spec.split_once('-') {
            (from.trim(), to.trim())
        } else {
            (spec, spec)
        };
        let from = from
            .parse::<usize>()
            .map_err(|_| format!("invalid line range `{spec}`"))?;
        let to = to
            .parse::<usize>()
            .map_err(|_| format!("invalid line range `{spec}`"))?;
        if from == 0 || to == 0 || to < from {
            return Err(format!("invalid line range `{spec}`"));
        }
        out.push((from, to));
    }
    Ok(out)
}

fn select_project(table: &StringTable, only_untranslated: bool) -> Vec<usize> {
    table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| !only_untranslated || !is_translated(s))
        .map(|(index, _)| index)
        .collect()
}

fn select_files(
    table: &StringTable,
    files: &[String],
    only_untranslated: bool,
) -> Result<Vec<usize>, String> {
    let mut resolved = std::collections::HashSet::new();
    for file in files {
        resolved.insert(store::resolve_file(table, file)?);
    }
    Ok(table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| resolved.contains(store::file_of(&s.key)))
        .filter(|(_, s)| !only_untranslated || !is_translated(s))
        .map(|(index, _)| index)
        .collect())
}

fn select_strings(
    table: &StringTable,
    file: &str,
    ranges: &[(usize, usize)],
    keys: &[String],
    skip_translated: bool,
) -> Result<Vec<usize>, String> {
    if ranges.is_empty() && keys.is_empty() {
        return Err("pass `lines` and/or `keys` to choose strings".into());
    }

    let file = store::resolve_file(table, file)?;
    let lines = line_numbers(table);
    let mut indices = Vec::new();

    if !ranges.is_empty() {
        let mut matched = 0usize;
        for (index, string) in table.strings.iter().enumerate() {
            if store::file_of(&string.key) != file {
                continue;
            }
            let line = lines[index];
            if ranges.iter().any(|(from, to)| line >= *from && line <= *to) {
                matched += 1;
                if !skip_translated || !is_translated(string) {
                    indices.push(index);
                }
            }
        }
        if matched == 0 {
            return Err(format!(
                "no strings in `{file}` match the requested line ranges"
            ));
        }
    }

    if !keys.is_empty() {
        let mut missing = Vec::new();
        for key in keys {
            match table
                .strings
                .iter()
                .enumerate()
                .find(|(_, string)| string.key == *key)
            {
                Some((index, string)) => {
                    if !skip_translated || !is_translated(string) {
                        indices.push(index);
                    }
                }
                None => missing.push(key.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(format!("keys not found: {}", missing.join(", ")));
        }
    }

    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

fn slice_bounds(total: usize, offset: usize, limit: usize) -> (usize, usize) {
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    (start, end)
}

fn is_translated(s: &GameString) -> bool {
    s.translation
        .as_deref()
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
}

fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::None => "none",
        Origin::Machine => "machine",
        Origin::Edited => "edited",
        Origin::Adopted => "adopted",
    }
}

fn string_json(s: &GameString, line: usize, include_keep: bool) -> Value {
    let mut value = json!({
        "key": s.key,
        "file": store::file_of(&s.key),
        "line": line,
        "source": s.source,
        "translation": s.translation,
        "origin": origin_name(s.origin),
        "problems": s.problems,
    });
    if include_keep {
        value["keep"] = json!(s.keep);
    }
    value
}

/// 1-based line number of each string within its own file.
fn line_numbers(table: &StringTable) -> Vec<usize> {
    let mut counters: HashMap<&str, usize> = HashMap::new();
    table
        .strings
        .iter()
        .map(|s| {
            let count = counters.entry(store::file_of(&s.key)).or_insert(0);
            *count += 1;
            *count
        })
        .collect()
}

fn cache_info(table: &LoadedTable) -> Value {
    json!({
        "available": true,
        "path": table.cache_path,
        "bytes": table.bytes,
        "modified_unix": store::modified_unix(table.modified),
    })
}

fn project_encryption_info(encryption: Option<&str>) -> Value {
    let encrypted = encryption.is_some();
    let supported = encryption
        .map(|kind| kind.eq_ignore_ascii_case("Protected XP3"))
        .unwrap_or(true);
    json!({
        "encrypted": encrypted,
        "type": encryption,
        "read_supported": supported,
        "write_supported": supported,
        "decrypt_on_read": encrypted && supported,
        "reencrypt_on_write": encrypted && supported,
    })
}

fn encryption_target(args: &Value) -> Result<(PathBuf, mima_core::EngineId), String> {
    let root = if let Some(raw) = str_arg(args, "path")? {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("`path` must not be empty".into());
        }
        let path = PathBuf::from(raw);
        if !path.is_dir() {
            return Err(format!("`path` is not a directory: {raw}"));
        }
        store::resolve_game_root(&path)
    } else {
        let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
        let root = store::resolve_game_root(Path::new(&project.path));
        if !root.is_dir() {
            return Err(format!("game folder not found: {}", root.display()));
        }
        root
    };
    let engine = mima_core::detect_engine(&root);
    if engine == mima_core::EngineId::Unsupported {
        return Err(format!("no supported game found under {}", root.display()));
    }
    Ok((root, engine))
}

fn root_has_file_i(root: &Path, name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().map(|t| t.is_file()).unwrap_or(false)
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
    })
}

fn script_cipher_label(modes: &[u8]) -> Option<String> {
    if modes.is_empty() {
        return None;
    }
    Some(
        modes
            .iter()
            .map(|mode| match mode {
                1 => "mode 1 (UTF-16LE bit permutation)".to_string(),
                other => format!("mode {other} (unsupported)"),
            })
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn get_encryption_info(args: &Value) -> Result<Value, String> {
    let (root, engine) = encryption_target(args)?;
    let root_str = root.to_string_lossy().into_owned();
    match engine {
        mima_core::EngineId::Kirikiri => {
            let info = mima_core::inspect_kirikiri_encryption(&root);
            let encrypted = info.protected;
            let cipher = script_cipher_label(&info.script_cipher_modes);
            let unsupported_mode = info.script_cipher_modes.iter().any(|&mode| mode != 1);
            let supported = !unsupported_mode;
            let archives: Vec<Value> = info
                .archives
                .iter()
                .map(|archive| {
                    json!({
                        "name": archive.name,
                        "readable": archive.readable,
                        "protected": archive.protected,
                        "marker": archive.marker,
                        "entries": archive.entries,
                        "protected_entries": archive.protected_entries,
                        "protected_scripts": archive.protected_scripts,
                        "protected_assets": archive.protected_assets,
                        "script_cipher": script_cipher_label(&archive.script_cipher_modes),
                        "script_cipher_modes": archive.script_cipher_modes,
                    })
                })
                .collect();
            Ok(json!({
                "path": root_str,
                "engine": engine.label(),
                "encrypted": encrypted,
                "encryption_type": if encrypted { Some("Protected XP3") } else { None },
                "read_supported": supported,
                "write_supported": supported,
                "decrypt_on_read": encrypted && supported,
                "reencrypt_on_write": encrypted && supported,
                "script_cipher": cipher,
                "details": {
                    "scheme": if encrypted { Some("Protected XP3") } else { None },
                    "outer_cipher": if encrypted {
                        Some("per-entry XOR byte = (adler32 >> 3) & 0xff")
                    } else {
                        None
                    },
                    "script_container": cipher,
                    "xp3dec_filter": root_has_file_i(&root, "xp3dec.tpm"),
                },
                "archives": archives,
                "notes": if encrypted {
                    json!([
                        "Mima decrypts protected payloads on read and re-encrypts modified entries on Apply.",
                        "Archive .sig signature files are left unchanged; a release-script signature check is bypassed when present, but external signature checks may still fail."
                    ])
                } else {
                    json!(["No Protected XP3 encryption detected in root-level archives."])
                },
            }))
        }
        mima_core::EngineId::RpgMakerMv | mima_core::EngineId::RpgMakerMz => {
            let data = mima_core::apply::data_dir(&root).map_err(|e| e.to_string())?;
            let system: Value = std::fs::read_to_string(data.join("System.json"))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            let has_images = system
                .get("hasEncryptedImages")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let has_audio = system
                .get("hasEncryptedAudio")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let key = system
                .get("encryptionKey")
                .and_then(Value::as_str)
                .unwrap_or("");
            let key_present = !key.trim().is_empty();
            let encrypted = has_images || has_audio;
            let supported = !has_images || key_present;
            Ok(json!({
                "path": root_str,
                "engine": engine.label(),
                "encrypted": encrypted,
                "encryption_type": if encrypted {
                    Some("RPG Maker asset encryption")
                } else {
                    None
                },
                "read_supported": supported,
                "write_supported": supported,
                "decrypt_on_read": encrypted && supported,
                "reencrypt_on_write": encrypted && supported,
                "script_cipher": null,
                "details": {
                    "has_encrypted_images": has_images,
                    "has_encrypted_audio": has_audio,
                    "encryption_key_present": key_present,
                    "encryption_key_length": key.chars().count(),
                },
                "archives": [],
                "notes": if encrypted {
                    json!(["Mima reads and rewrites encrypted RPG Maker images using System.json encryptionKey."])
                } else {
                    json!([])
                },
            }))
        }
        mima_core::EngineId::RenPy => Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "read_supported": true,
            "write_supported": true,
            "decrypt_on_read": false,
            "reencrypt_on_write": false,
            "script_cipher": null,
            "details": {},
            "archives": [],
            "notes": ["No archive encryption is handled for Ren'Py projects."],
        })),
        mima_core::EngineId::Unsupported => {
            Err(format!("no supported game found under {}", root.display()))
        }
    }
}

fn verify_encryption_roundtrip(args: &Value) -> Result<Value, String> {
    let (root, engine) = encryption_target(args)?;
    let root_str = root.to_string_lossy().into_owned();
    if engine != mima_core::EngineId::Kirikiri {
        return Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "ok": true,
            "protected_entries": 0,
            "script_entries": 0,
            "verified": 0,
            "mismatches": 0,
            "archives": [],
            "message": "Round-trip verification currently checks KiriKiri Protected XP3 archives only.",
        }));
    }
    let archive = str_arg(args, "archive")?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let report =
        mima_core::verify_kirikiri_roundtrip(&root, archive.as_deref()).map_err(|e| e.to_string())?;
    let info = mima_core::inspect_kirikiri_encryption(&root);
    let encrypted = report.protected_entries > 0 || info.protected;
    let archives: Vec<Value> = report
        .archives
        .iter()
        .map(|archive| {
            json!({
                "name": archive.name,
                "readable": archive.readable,
                "error": archive.error,
                "protected_entries": archive.protected_entries,
                "script_entries": archive.script_entries,
                "verified": archive.verified,
                "mismatches": archive.mismatches,
            })
        })
        .collect();
    Ok(json!({
        "path": root_str,
        "engine": engine.label(),
        "encrypted": encrypted,
        "encryption_type": if encrypted { Some("Protected XP3") } else { None },
        "ok": report.ok,
        "protected_entries": report.protected_entries,
        "script_entries": report.script_entries,
        "verified": report.verified,
        "mismatches": report.mismatch_count,
        "archives": archives,
        "message": if report.protected_entries == 0 {
            "No protected XP3 entries found to verify."
        } else if report.ok {
            "All protected entries round-tripped byte-exactly."
        } else {
            "Protected-entry round-trip verification found mismatches."
        },
    }))
}

// ─── Tools ───────────────────────────────────────────────────────────────

fn list_projects(args: &Value) -> Result<Value, String> {
    let refresh = bool_arg(args, "refresh", false)?;
    let projects = store::projects()?;

    let mut rows = Vec::with_capacity(projects.len());
    for project in &projects {
        let loaded = if refresh {
            store::load_table(project).ok()
        } else {
            None
        };

        let row = match loaded {
            Some(table) => {
                let stats = store::totals(&table.table);
                json!({
                    "id": project.id,
                    "name": project.name,
                    "path": project.path,
                    "engine": project.engine,
                    "encryption": project.encryption,
                    "encryption_info": project_encryption_info(project.encryption.as_deref()),
                    "string_count": stats.strings,
                    "translated": stats.translated,
                    "untranslated": stats.untranslated,
                    "percent": stats.percent,
                    "cache_available": true,
                    "counts_source": "strings.jsonl",
                    "extracting": store::is_extracting(&project.path),
                    "source_language": project.source_lang,
                    "target_language": project.target_lang,
                    "style": project.style,
                    "translate_plugins": project.translate_plugins,
                })
            }
            None => json!({
                "id": project.id,
                "name": project.name,
                "path": project.path,
                "engine": project.engine,
                "encryption": project.encryption,
                "encryption_info": project_encryption_info(project.encryption.as_deref()),
                "string_count": project.strings,
                "translated": project.translated,
                "untranslated": project.strings.saturating_sub(project.translated),
                "percent": store::percent(project.translated, project.strings),
                "cache_available": store::cache_exists(project),
                "counts_source": "projects.json",
                "extracting": store::is_extracting(&project.path),
                "source_language": project.source_lang,
                "target_language": project.target_lang,
                "style": project.style,
                "translate_plugins": project.translate_plugins,
            }),
        };
        rows.push(row);
    }

    Ok(json!({
        "count": rows.len(),
        "projects": rows,
        "hint": "Pass a project id (or a unique name/path substring) as `project` to get_project, list_files, get_file, search_strings, or the translate_* tools.",
    }))
}

fn create_project(args: &Value) -> Result<Value, String> {
    let raw_path = required_str(args, "path")?;
    let path = std::path::PathBuf::from(&raw_path);
    if !path.is_dir() {
        return Err(format!("`path` is not a directory: {raw_path}"));
    }
    let root = store::resolve_game_root(&path);
    let engine = mima_core::detect_engine(&root);
    if engine == mima_core::EngineId::Unsupported {
        return Err(format!(
            "no supported game found under {} (looked for RPG Maker data/System.json, \
             KiriKiri *.xp3 archives, or Ren'Py game/ scripts)",
            root.display()
        ));
    }
    let root_str = root.to_string_lossy().into_owned();
    let encryption = if engine == mima_core::EngineId::Kirikiri {
        mima_core::detect_kirikiri_encryption(&root)
    } else {
        None
    };
    let existing = store::projects()?
        .into_iter()
        .find(|p| same_path(&p.path, &root_str));

    let name = match str_arg(args, "name")? {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => existing
            .as_ref()
            .map(|p| p.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| default_project_name(&root)),
    };
    let source_lang = match str_arg(args, "source_language")? {
        Some(value) => Some(value),
        None => existing.as_ref().and_then(|p| p.source_lang.clone()),
    };
    let target_lang = match str_arg(args, "target_language")? {
        Some(value) => Some(value),
        None => existing.as_ref().and_then(|p| p.target_lang.clone()),
    };
    let style = match str_arg(args, "style")? {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() || value.eq_ignore_ascii_case("default") {
                None
            } else {
                Some(value.to_string())
            }
        }
        None => existing.as_ref().and_then(|p| p.style.clone()),
    };
    let translate_plugins = match args.get("translate_plugins") {
        None | Some(Value::Null) => existing
            .as_ref()
            .map(|p| p.translate_plugins)
            .unwrap_or(false),
        _ => bool_arg(args, "translate_plugins", false)?,
    };
    let extract = bool_arg(args, "extract", true)?;
    let wait_seconds = usize_arg(args, "wait_seconds", 20, 0, 600)?;

    let created = existing.is_none();
    let mut entry = store::ProjectEntry {
        id: existing
            .as_ref()
            .map(|p| p.id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(store::new_project_id),
        name,
        path: root_str,
        engine: engine.label().to_string(),
        encryption,
        strings: existing.as_ref().map(|p| p.strings).unwrap_or(0),
        translated: existing.as_ref().map(|p| p.translated).unwrap_or(0),
        source_lang,
        target_lang,
        style,
        translate_plugins,
    };
    store::save_project(&entry)?;

    let mut status = "registered";
    let mut error: Option<String> = None;
    let cache = if extract {
        let cache = store::prepare_cache_path(&entry)
            .ok_or_else(|| "cannot determine the project cache path".to_string())?;
        store::start_extraction(root.clone(), entry.clone())?;
        let ready = store::wait_extraction(
            &entry.path,
            std::time::Duration::from_secs(wait_seconds as u64),
        );
        if let Some(updated) = store::projects()?
            .into_iter()
            .find(|p| p.id == entry.id || p.path == entry.path)
        {
            entry.strings = updated.strings;
            entry.translated = updated.translated;
            entry.encryption = updated.encryption;
        }
        if store::is_extracting(&entry.path) {
            status = "extracting";
        } else if let Some(e) = store::extraction_error(&entry.path) {
            status = "failed";
            error = Some(e);
        } else if cache.is_file() {
            status = "ready";
        } else if ready {
            status = "failed";
            error = Some("extraction finished but no cache was written".into());
        } else {
            status = "extracting";
        }
        Some(cache)
    } else {
        None
    };

    Ok(json!({
        "created": created,
        "status": status,
        "extracted": status == "ready",
        "error": error,
        "project": {
            "id": entry.id,
            "name": entry.name,
            "path": entry.path,
            "engine": entry.engine,
            "encryption": entry.encryption,
            "encryption_info": project_encryption_info(entry.encryption.as_deref()),
            "source_language": entry.source_lang,
            "target_language": entry.target_lang,
            "style": entry.style,
            "translate_plugins": entry.translate_plugins,
        },
        "cache": cache.map(|c| c.to_string_lossy().into_owned()),
        "string_count": entry.strings,
        "translated": entry.translated,
        "hint": if status == "extracting" {
            "Extraction is still running in the background. Call list_projects or \
             get_project until this project's `extracting` flag is false."
        } else {
            "Use get_project, list_files, or translate_project with this project id."
        },
    }))
}

fn same_path(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (
        std::fs::canonicalize(a).ok(),
        std::fs::canonicalize(b).ok(),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn default_project_name(root: &std::path::Path) -> String {
    let file = root.file_name().map(|n| n.to_string_lossy().into_owned());
    if matches!(file.as_deref(), Some("www") | Some("Game")) {
        if let Some(parent) = root.parent().and_then(|p| p.file_name()) {
            return parent.to_string_lossy().into_owned();
        }
    }
    file.unwrap_or_else(|| "Project".into())
}

fn get_project(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let include_files = bool_arg(args, "include_files", true)?;
    let glossary = store::glossary_summary(&project);

    match store::load_table(&project) {
        Ok(table) => {
            let stats = store::totals(&table.table);
            let files = store::file_rows(&table.table);
            let mut out = json!({
                "id": project.id,
                "name": project.name,
                "path": project.path,
                "engine": project.engine,
                "encryption": project.encryption,
                "encryption_info": project_encryption_info(project.encryption.as_deref()),
                "cache_available": true,
                "extracting": store::is_extracting(&project.path),
                "cache": cache_info(&table),
                "string_count": stats.strings,
                "translated": stats.translated,
                "untranslated": stats.untranslated,
                "percent": stats.percent,
                "source_chars": stats.source_chars,
                "translation_chars": stats.translation_chars,
                "strings_with_problems": stats.strings_with_problems,
                "by_origin": stats.by_origin,
                "problems": stats.problems,
                "file_count": files.len(),
                "glossary": glossary,
                "translation_settings": store::settings_summary(),
                "project_translation": store::project_translation(&project),
            });
            if include_files {
                out["files"] = json!(files);
            }
            Ok(out)
        }
        Err(note) => Ok(json!({
            "id": project.id,
            "name": project.name,
            "path": project.path,
            "engine": project.engine,
            "encryption": project.encryption,
            "encryption_info": project_encryption_info(project.encryption.as_deref()),
            "cache_available": false,
            "extracting": store::is_extracting(&project.path),
            "string_count": project.strings,
            "translated": project.translated,
            "untranslated": project.strings.saturating_sub(project.translated),
            "percent": store::percent(project.translated, project.strings),
            "counts_source": "projects.json",
            "glossary": glossary,
            "translation_settings": store::settings_summary(),
            "project_translation": store::project_translation(&project),
            "note": note,
        })),
    }
}

fn list_files(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let (offset, limit) = pagination(args)?;
    let sort = str_arg(args, "sort")?.unwrap_or_else(|| "name".into());
    if !matches!(sort.as_str(), "name" | "untranslated" | "size") {
        return Err("`sort` must be one of: name, untranslated, size".into());
    }

    let table = store::load_table(&project)?;
    let mut rows = store::file_rows(&table.table);
    match sort.as_str() {
        "untranslated" => rows.sort_by(|a, b| {
            b.untranslated
                .cmp(&a.untranslated)
                .then_with(|| a.file.cmp(&b.file))
        }),
        "size" => rows.sort_by(|a, b| b.strings.cmp(&a.strings).then_with(|| a.file.cmp(&b.file))),
        _ => {}
    }

    let (start, end) = slice_bounds(rows.len(), offset, limit);
    let has_more = end < rows.len();
    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "file_count": rows.len(),
        "sort": sort,
        "offset": offset,
        "limit": limit,
        "returned": end - start,
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "files": &rows[start..end],
    }))
}

fn translate_project(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let only_untranslated = bool_arg(args, "only_untranslated", true)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_project(loaded.table.as_ref(), only_untranslated);
    let scope = if only_untranslated {
        "project (untranslated strings)".to_string()
    } else {
        "project (all strings)".to_string()
    };
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translate_files(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let files = string_array_arg(args, "files")?
        .filter(|files| !files.is_empty())
        .ok_or_else(|| "`files` must list at least one file".to_string())?;
    let only_untranslated = bool_arg(args, "only_untranslated", true)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_files(loaded.table.as_ref(), &files, only_untranslated)?;
    let scope = format!(
        "files: {}{}",
        files.join(", "),
        if only_untranslated {
            " (untranslated strings)"
        } else {
            " (all strings)"
        }
    );
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translate_strings(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let file = required_str(args, "file")?;
    let ranges = line_ranges_arg(args, "lines")?;
    let keys = string_array_arg(args, "keys")?.unwrap_or_default();
    let skip_translated = bool_arg(args, "skip_translated", false)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_strings(
        loaded.table.as_ref(),
        &file,
        &ranges,
        &keys,
        skip_translated,
    )?;
    if indices.is_empty() {
        return Ok(json!({
            "status": "nothing-to-do",
            "targets": 0,
            "message": "The selected strings are already translated.",
        }));
    }
    let scope = format!(
        "strings: {file} ({} selected{})",
        indices.len(),
        if skip_translated {
            ", untranslated only"
        } else {
            ""
        }
    );
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translation_status(args: &Value) -> Result<Value, String> {
    crate::jobs::status(str_arg(args, "job")?.as_deref())
}

fn translation_cancel(args: &Value) -> Result<Value, String> {
    crate::jobs::cancel(str_arg(args, "job")?.as_deref())
}

fn get_file(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let file_query = required_str(args, "file")?;
    let (offset, limit) = pagination(args)?;
    let untranslated_only = bool_arg(args, "untranslated_only", false)?;
    let include_keep = bool_arg(args, "include_keep", false)?;
    let needle = str_arg(args, "query")?
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    let table = store::load_table(&project)?;
    let file = store::resolve_file(&table.table, &file_query)?;
    let stats = store::file_stats(&table.table)
        .remove(&file)
        .ok_or_else(|| format!("file `{file}` has no strings"))?;
    let lines = line_numbers(&table.table);

    let matches: Vec<usize> = table
        .table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| store::file_of(&s.key) == file)
        .filter(|(_, s)| !untranslated_only || !is_translated(s))
        .filter(|(_, s)| match &needle {
            Some(q) => {
                s.source.to_lowercase().contains(q)
                    || s.translation
                        .as_deref()
                        .map(|t| t.to_lowercase().contains(q))
                        .unwrap_or(false)
            }
            None => true,
        })
        .map(|(index, _)| index)
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let strings: Vec<Value> = matches[start..end]
        .iter()
        .map(|&index| string_json(&table.table.strings[index], lines[index], include_keep))
        .collect();
    let has_more = end < matches.len();

    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "file": file,
        "summary": stats,
        "filtered_total": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": strings.len(),
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "strings": strings,
    }))
}

fn search_strings(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let query = required_str(args, "query")?;
    let (offset, limit) = pagination(args)?;
    let fields = str_arg(args, "fields")?.unwrap_or_else(|| "both".into());
    if !matches!(fields.as_str(), "both" | "source" | "translation") {
        return Err("`fields` must be one of: both, source, translation".into());
    }
    let include_keep = bool_arg(args, "include_keep", false)?;

    let table = store::load_table(&project)?;
    let file_filter = match str_arg(args, "file")? {
        Some(f) if !f.trim().is_empty() => Some(store::resolve_file(&table.table, &f)?),
        _ => None,
    };
    let lines = line_numbers(&table.table);

    let needle = query.to_lowercase();
    let search_source = fields != "translation";
    let search_translation = fields != "source";

    let matches: Vec<usize> = table
        .table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| match &file_filter {
            Some(file) => store::file_of(&s.key) == file,
            None => true,
        })
        .filter(|(_, s)| {
            (search_source && s.source.to_lowercase().contains(&needle))
                || (search_translation
                    && s.translation
                        .as_deref()
                        .map(|t| t.to_lowercase().contains(&needle))
                        .unwrap_or(false))
        })
        .map(|(index, _)| index)
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let strings: Vec<Value> = matches[start..end]
        .iter()
        .map(|&index| string_json(&table.table.strings[index], lines[index], include_keep))
        .collect();
    let has_more = end < matches.len();

    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "query": query,
        "fields": fields,
        "file": file_filter,
        "total_matches": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": strings.len(),
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "matches": strings,
    }))
}

fn get_glossary(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let (offset, limit) = pagination(args)?;
    let needle = str_arg(args, "query")?
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    let glossary = store::load_glossary(&project)?;
    let matches: Vec<&mima_core::GlossaryEntry> = glossary
        .entries
        .iter()
        .filter(|entry| match &needle {
            Some(q) => {
                entry.source.to_lowercase().contains(q) || entry.target.to_lowercase().contains(q)
            }
            None => true,
        })
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let has_more = end < matches.len();
    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "total_entries": glossary.entries.len(),
        "filtered_total": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": end - start,
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "entries": &matches[start..end],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(key: &str, source: &str, translation: Option<&str>) -> GameString {
        GameString {
            key: key.into(),
            source: source.into(),
            translation: translation.map(str::to_string),
            origin: if translation.is_some() {
                Origin::Machine
            } else {
                Origin::None
            },
            keep: Vec::new(),
            problems: Vec::new(),
        }
    }

    fn table() -> StringTable {
        StringTable {
            strings: vec![
                string("Actors.json#1/name", "Alice", None),
                string("Actors.json#1/profile", "Hero", Some("Hero EN")),
                string("Items.json#1/name", "Potion", None),
                string("Items.json#1/desc", "Heals", None),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn create_project_registers_and_extracts() {
        let base = std::env::temp_dir().join(format!(
            "mima-mcp-create-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let home = base.join("home");
        let game = base.join("Game").join("www");
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::create_dir_all(game.join("js")).unwrap();
        std::fs::write(
            game.join("data").join("System.json"),
            r#"{"gameTitle":"ゲーム","terms":{"basic":["攻撃"]}}"#,
        )
        .unwrap();
        std::fs::write(game.join("js").join("rpg_core.js"), "// core").unwrap();

        let old_home = std::env::var_os("HOME");
        std::env::set_var("HOME", &home);
        let first = create_project(&json!({
            "path": game.to_string_lossy(),
            "name": "Test Game"
        }));
        let second = create_project(&json!({
            "path": game.to_string_lossy(),
            "target_language": "French"
        }));
        if let Some(old) = &old_home {
            std::env::set_var("HOME", old);
        } else {
            std::env::remove_var("HOME");
        }

        let first = first.unwrap();
        assert_eq!(first["created"], true);
        assert_eq!(first["project"]["name"], "Test Game");
        assert_eq!(first["project"]["engine"], "RPG Maker MV");
        assert_eq!(first["project"]["encryption_info"]["encrypted"], false);
        assert_eq!(first["project"]["encryption_info"]["read_supported"], true);
        assert!(first["string_count"].as_u64().unwrap() >= 2);
        assert!(std::path::Path::new(first["cache"].as_str().unwrap()).is_file());

        let second = second.unwrap();
        assert_eq!(second["created"], false);
        assert_eq!(second["project"]["id"], first["project"]["id"]);
        assert_eq!(second["project"]["name"], "Test Game");
        assert_eq!(second["project"]["target_language"], "French");
        assert_eq!(second["string_count"], first["string_count"]);

        let index = home.join(".config/Mima/projects.json");
        let entries: Vec<store::ProjectEntry> =
            serde_json::from_str(&std::fs::read_to_string(index).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, first["project"]["id"].as_str().unwrap());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn encryption_info_tools_are_exposed_and_inspect_paths() {
        let base = std::env::temp_dir().join(format!(
            "mima-mcp-encryption-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let game = base.join("Game");
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::create_dir_all(game.join("js")).unwrap();
        std::fs::write(
            game.join("data").join("System.json"),
            r#"{"gameTitle":"Game","hasEncryptedImages":true,"hasEncryptedAudio":false,"encryptionKey":"00112233445566778899aabbccddeeff"}"#,
        )
        .unwrap();
        std::fs::write(game.join("js").join("rpg_core.js"), "// core").unwrap();

        let defs = definitions();
        let names: Vec<&str> = defs
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert!(names.contains(&"get_encryption_info"));
        assert!(names.contains(&"verify_encryption_roundtrip"));

        let info = get_encryption_info(&json!({"path": game.to_string_lossy()})).unwrap();
        assert_eq!(info["engine"], "RPG Maker MV");
        assert_eq!(info["encrypted"], true);
        assert_eq!(info["read_supported"], true);
        assert_eq!(info["write_supported"], true);
        assert_eq!(info["details"]["has_encrypted_images"], true);
        assert_eq!(info["details"]["encryption_key_present"], true);

        let verify =
            verify_encryption_roundtrip(&json!({"path": game.to_string_lossy()})).unwrap();
        assert_eq!(verify["ok"], true);
        assert!(verify["message"]
            .as_str()
            .unwrap()
            .contains("KiriKiri"));

        let protected = project_encryption_info(Some("Protected XP3"));
        assert_eq!(protected["encrypted"], true);
        assert_eq!(protected["type"], "Protected XP3");
        assert_eq!(protected["decrypt_on_read"], true);
        assert_eq!(protected["reencrypt_on_write"], true);
        let plain = project_encryption_info(None);
        assert_eq!(plain["encrypted"], false);
        assert_eq!(plain["decrypt_on_read"], false);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn line_numbers_restart_for_each_file() {
        assert_eq!(line_numbers(&table()), vec![1, 2, 1, 2]);
    }

    #[test]
    fn line_ranges_accept_ranges_and_numbers() {
        let args = json!({"lines": ["5-9", "12", 3]});
        assert_eq!(
            line_ranges_arg(&args, "lines").unwrap(),
            vec![(5, 9), (12, 12), (3, 3)]
        );
        let args = json!({"lines": ["5 to 9", "12..14"]});
        assert_eq!(
            line_ranges_arg(&args, "lines").unwrap(),
            vec![(5, 9), (12, 14)]
        );
        assert!(line_ranges_arg(&json!({"lines": ["9-5"]}), "lines").is_err());
        assert!(line_ranges_arg(&json!({"lines": ["0"]}), "lines").is_err());
    }

    #[test]
    fn select_strings_by_line_and_key() {
        let t = table();
        let by_line = select_strings(&t, "Actors.json", &[(1, 1)], &[], false).unwrap();
        assert_eq!(by_line, vec![0]);

        let by_key =
            select_strings(&t, "Items.json", &[], &["Items.json#1/desc".into()], false).unwrap();
        assert_eq!(by_key, vec![3]);

        let skip = select_strings(&t, "Actors.json", &[(1, 2)], &[], true).unwrap();
        assert_eq!(skip, vec![0]);

        assert!(select_strings(&t, "Actors.json", &[], &["missing".into()], false).is_err());
    }
}
