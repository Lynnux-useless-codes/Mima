//! Minimal JSON-RPC 2.0 / MCP message handling.
//!
//! Only the stable surface is advertised: initialize, ping, tools/list,
//! and tools/call. Notifications produce no response.

use serde_json::{json, Value};

use crate::tools;

const LATEST_PROTOCOL: &str = "2025-06-18";
const SERVER_NAME: &str = "mima";
const SERVER_TITLE: &str = "Mima Translation";

const INSTRUCTIONS: &str = "\
Mima is a local game-translation tool. This server exposes its projects and can start translations.

Workflow:
  0. create_project — register a game folder and extract its strings (path, optional
     name/languages/style/translate_plugins). Returns status `ready` or `extracting`.
  1. list_projects — see known projects and their ids.
  2. get_project — full translation stats plus a per-file summary.
  3. list_files — paginated per-file statistics.
  4. get_file — read strings; every string has a 1-based `line` within its file.
  5. search_strings — find text across a project.
  6. get_glossary — read fixed terminology.
  7. translate_strings — translate selected lines/ranges or exact keys in one file,
     e.g. file=Actors.json, lines=[\"5-9\",\"12\"].
  8. translate_files — translate one or more files.
  9. translate_project — translate the whole project (only untranslated by default).
 10. translation_status / translation_cancel — poll or stop the background job.
 11. get_encryption_info — inspect archive/asset encryption type and whether Mima can
     decrypt on read and re-encrypt on Apply (project or explicit path).
 12. verify_encryption_roundtrip — read-only KiriKiri Protected XP3 check that decrypts
     and re-encrypts every protected entry in memory and reports mismatches (optional
     archive filename).

Extraction runs in the background. If create_project returns `extracting`, poll
list_projects or get_project until `extracting` is false before translating.

Save Editor tools (direct save files only; folders are rejected, never scanned):
  load_save — load one save file path into the session (JSON/SAV, KiriKiri, RPG
    Maker MV, Ren'Py, OpenBOR, Unity .NET, Easy Save 3). Returns format/counts.
  get_save_info — format, field counts, top-level keys, staged pending changes.
  list_save_fields — paginated/searchable editable fields (path, kind, value).
  get_save_field — one field's value/context and saved notes from saves.jsonl.
  set_save_values — stage edits in memory only; does NOT write the file.
  write_save — write staged edits to disk; requires confirm=true and keeps a
    .bak backup. Review pending_changes and get the user's confirmation first.
  discard_save_changes — reload from disk and drop staged edits.

A `project` argument may be an id, an exact name/path, or a unique substring;
it can be omitted when only one project exists. Large lists are paginated with
offset/limit. Translation tools write the project's strings cache after each
batch; they use the app's configured AI provider (Ollama, OpenCode or Claude), model,
prompt and glossary, plus the project's source/target/style overrides, and only
one translation job runs at a time. Keep Mima (or the mima-mcp process) running
until the job finishes; the desktop app reloads external changes when it ends.";

pub fn parse_error(message: &str) -> Value {
    error_value(Value::Null, -32700, &format!("Parse error: {message}"))
}

pub fn handle_message(msg: &Value) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        if batch.is_empty() {
            return Some(error_value(
                Value::Null,
                -32600,
                "Invalid Request: empty batch",
            ));
        }
        let responses: Vec<Value> = batch.iter().filter_map(handle_single).collect();
        return if responses.is_empty() {
            None
        } else {
            Some(Value::Array(responses))
        };
    }
    handle_single(msg)
}

fn handle_single(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str);

    let Some(method) = method else {
        let id = id?;
        return Some(error_value(id, -32600, "Invalid Request: missing method"));
    };

    // Notifications (no id) never get a response.
    let id = id?;

    match method {
        "initialize" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(LATEST_PROTOCOL);
            let protocol = negotiate_protocol(requested);
            Some(success(
                id,
                json!({
                    "protocolVersion": protocol,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "title": SERVER_TITLE,
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": INSTRUCTIONS,
                }),
            ))
        }
        "ping" => Some(success(id, json!({}))),
        "tools/list" => Some(success(id, json!({ "tools": tools::definitions() }))),
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            if name.is_empty() {
                return Some(error_value(id, -32602, "Invalid params: missing tool name"));
            }

            match tools::call(name, &arguments) {
                Ok(result) => {
                    let text = serde_json::to_string(&result)
                        .unwrap_or_else(|e| format!("failed to serialize tool result: {e}"));
                    Some(success(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false,
                        }),
                    ))
                }
                Err(message) => Some(success(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": format!("Error: {message}") }],
                        "isError": true,
                    }),
                )),
            }
        }
        // Clients may probe these even without matching capabilities.
        "resources/list" => Some(success(id, json!({ "resources": [] }))),
        "resources/templates/list" => Some(success(id, json!({ "resourceTemplates": [] }))),
        "prompts/list" => Some(success(id, json!({ "prompts": [] }))),
        "logging/setLevel" => Some(success(id, json!({}))),
        other => Some(error_value(
            id,
            -32601,
            &format!("Method not found: {other}"),
        )),
    }
}

fn negotiate_protocol(requested: &str) -> &'static str {
    match requested {
        "2024-11-05" => "2024-11-05",
        "2025-03-26" => "2025-03-26",
        "2025-06-18" => "2025-06-18",
        "2025-11-25" => "2025-11-25",
        _ => LATEST_PROTOCOL,
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_value(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}
