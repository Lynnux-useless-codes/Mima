#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-mcp-save-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn call_ok(name: &str, args: Value) -> Value {
        call(name, &args)
            .unwrap_or_else(|| panic!("unknown save tool {name}"))
            .unwrap_or_else(|e| panic!("{name} failed: {e}"))
    }

    fn call_err(name: &str, args: Value) -> String {
        call(name, &args)
            .unwrap_or_else(|| panic!("unknown save tool {name}"))
            .err()
            .unwrap_or_else(|| panic!("{name} unexpectedly succeeded"))
    }

    #[test]
    fn save_tools_reject_directories() {
        let dir = temp_dir("dir-reject");
        let path = dir.to_string_lossy().into_owned();
        let err = call_err("load_save", json!({"path": path}));
        assert!(err.contains("directory"), "{err}");
        assert!(err.contains("direct save file"), "{err}");
        let err = call_err("get_save_info", json!({"path": path}));
        assert!(err.contains("direct save file"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_view_stage_confirm_write_and_discard() {
        let dir = temp_dir("json-flow");
        let path = dir.join("save.json");
        let original = r#"{"gold":10,"name":"A","ratio":0.0,"alive":true,"items":[{"id":1},{"id":2}]}"#;
        std::fs::write(&path, original).unwrap();
        let path_str = path.to_string_lossy().into_owned();

        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["status"], "loaded");
        assert_eq!(loaded["format"], "JSON save");
        assert_eq!(loaded["field_count"], 6);
        assert_eq!(loaded["top_level_keys"], json!(["gold", "name", "ratio", "alive", "items"]));
        assert_eq!(loaded["dirty"], false);

        let info = call_ok("get_save_info", json!({"path": path_str}));
        assert_eq!(info["field_count"], 6);
        assert_eq!(info["kinds"]["int"], 3);
        assert_eq!(info["kinds"]["string"], 1);
        assert_eq!(info["kinds"]["float"], 1);
        assert_eq!(info["kinds"]["bool"], 1);

        let all = call_ok("list_save_fields", json!({"path": path_str, "limit": 3}));
        assert_eq!(all["total_fields"], 6);
        assert_eq!(all["returned"], 3);
        assert_eq!(all["has_more"], true);
        assert_eq!(all["next_offset"], 3);
        assert_eq!(all["fields"][0]["path"], "gold");
        assert_eq!(all["fields"][0]["kind"], "int");
        assert_eq!(all["fields"][0]["value"], 10);

        let filtered = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "ITEMS", "kind": "int"}),
        );
        assert_eq!(filtered["filtered_fields"], 2);
        assert_eq!(filtered["fields"][0]["path"], "items[0].id");
        assert_eq!(filtered["fields"][1]["value"], 2);

        let field = call_ok(
            "get_save_field",
            json!({"path": path_str, "field": "items[1].id"}),
        );
        assert_eq!(field["value"], 2);
        assert_eq!(field["template"], "items[].id");

        // Stage changes in memory; disk file stays untouched.
        let staged = call_ok(
            "set_save_values",
            json!({
                "path": path_str,
                "edits": [
                    {"path": "gold", "value": 99},
                    {"path": "name", "value": "B"},
                    {"path": "ratio", "value": "1.5"},
                    {"path": "alive", "value": false},
                    {"path": "items[1].id", "value": 22}
                ]
            }),
        );
        assert_eq!(staged["written"], false);
        assert_eq!(staged["dirty"], true);
        assert_eq!(staged["pending_count"], 5);
        assert_eq!(staged["pending_changes"][0]["old"], 10);
        assert_eq!(staged["pending_changes"][0]["new"], 99);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        // A staged view reflects the new values and original values.
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 99);
        let field = call_ok("get_save_field", json!({"path": path_str, "field": "gold"}));
        assert_eq!(field["value"], 99);
        assert_eq!(field["original_value"], 10);
        assert_eq!(field["pending"], true);

        // Writing requires explicit confirmation.
        let refused = call_err("write_save", json!({"path": path_str, "confirm": false}));
        assert!(refused.contains("confirm"), "{refused}");
        let refused = call_err("write_save", json!({"path": path_str}));
        assert!(refused.contains("confirm"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        let written = call_ok("write_save", json!({"path": path_str, "confirm": true}));
        assert_eq!(written["written"], true);
        assert_eq!(written["changed_fields"], 5);
        assert_eq!(written["backup_created"], true);
        assert_eq!(written["dirty"], false);
        assert_eq!(std::fs::read_to_string(dir.join("save.json.bak")).unwrap(), original);
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("\"gold\":99"), "{on_disk}");
        assert!(on_disk.contains("\"name\":\"B\""), "{on_disk}");
        assert!(on_disk.contains("\"ratio\":1.5"), "{on_disk}");
        assert!(on_disk.contains("\"alive\":false"), "{on_disk}");
        assert!(on_disk.contains("\"id\":22"), "{on_disk}");
        let reloaded = call_ok("get_save_info", json!({"path": path_str}));
        assert_eq!(reloaded["dirty"], false);
        assert_eq!(reloaded["pending_count"], 0);

        // Stage then discard: disk file and session stay at the written value.
        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 5}]}),
        );
        let discarded = call_ok("discard_save_changes", json!({"path": path_str}));
        assert_eq!(discarded["discarded_changes"], 1);
        assert_eq!(discarded["dirty"], false);
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 99);

        // Editing back to the original baseline clears the pending change.
        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 1}]}),
        );
        let staged = call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 99}]}),
        );
        assert_eq!(staged["pending_count"], 0);
        assert_eq!(staged["dirty"], false);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_validate_edits_and_disk_staleness() {
        let dir = temp_dir("validation");
        let path = dir.join("save.json");
        std::fs::write(&path, r#"{"gold":1,"name":"x","f":1.0,"b":true}"#).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        call_ok("load_save", json!({"path": path_str}));

        // Unknown field.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "missing", "value": 2}]}),
        );
        assert!(err.contains("not found"), "{err}");
        // Wrong value type.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": "nope"}]}),
        );
        assert!(err.contains("invalid integer"), "{err}");
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "name", "value": 3}]}),
        );
        assert!(err.contains("string"), "{err}");
        // No partial application after a failing edit.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [
                {"path": "gold", "value": 5},
                {"path": "name", "value": 4}
            ]}),
        );
        assert!(err.contains("string"), "{err}");
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 1);

        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 5}]}),
        );
        // External change invalidates the write.
        std::fs::write(&path, r#"{"gold":2,"name":"x","f":1.0,"b":true}"#).unwrap();
        let err = call_err("write_save", json!({"path": path_str, "confirm": true}));
        assert!(err.contains("changed on disk"), "{err}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"gold\":2"));

        let reloaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(reloaded["discarded_pending_changes"], 1);
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_load_direct_es3_txt_file_read_only() {
        let path = PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/KeganiLab/NtrHouse/Save/Save1.txt",
        );
        if !path.is_file() {
            return;
        }
        let before = std::fs::read(&path).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["format"], "Easy Save 3 save");
        assert_eq!(loaded["dirty"], false);
        let fields = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "CurrentGold"}),
        );
        assert!(fields["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "CurrentGold.value"));
        // No metadata wrappers are advertised as editable fields.
        let meta = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "__type", "limit": 1}),
        );
        assert_eq!(meta["filtered_fields"], 0);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn save_tools_edit_es3_fixture_and_keep_encryption() {
        let dir = temp_dir("es3");
        let path = dir.join("slot.es3");
        let fixture = include_bytes!("../../../mima-core/tests/fixtures/es3_sample.es3");
        std::fs::write(&path, fixture).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["format"], "Easy Save 3 save");
        let fields = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "gold.value"}),
        );
        assert_eq!(fields["fields"][0]["value"], 0);
        let staged = call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [
                {"path": "gold.value", "value": 4321},
                {"path": "dict.value.-7.value", "value": false}
            ]}),
        );
        assert_eq!(staged["pending_count"], 2);
        call_ok("write_save", json!({"path": path_str, "confirm": true}));
        assert_eq!(std::fs::read(dir.join("slot.es3.bak")).unwrap(), fixture);
        let written = std::fs::read(&path).unwrap();
        assert_ne!(written, fixture);
        assert!(mima_core::nrbf::looks_like_nrbf_save(&written) == false);
        let loaded = mima_core::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(loaded.root["gold"]["value"], 4321);
        assert_eq!(loaded.root["dict"]["value"]["-7"]["value"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tool_definitions_are_distinct_and_dispatchable() {
        let defs = definitions();
        let names: Vec<&str> = defs
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        for expected in [
            "load_save",
            "get_save_info",
            "list_save_fields",
            "get_save_field",
            "set_save_values",
            "write_save",
            "discard_save_changes",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
            assert!(call(expected, &json!({})).is_some());
        }
        assert_eq!(
            names.len(),
            names.iter().collect::<std::collections::HashSet<_>>().len()
        );
        assert!(call("not_a_tool", &json!({})).is_none());
        let all = crate::tools::definitions();
        let all_names: Vec<&str> = all
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert!(all_names.contains(&"load_save"));
        assert!(all_names.contains(&"list_projects"));
    }
}
