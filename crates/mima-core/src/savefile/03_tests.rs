#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_flat_save_in_order() {
        // Unity-style flat save: compact, mixed ints/floats/strings.
        let text = r#"{"SaveSe":0.0,"Namae":"abc","start1":0,"SaveBgm":0.5}"#;
        let loaded = load_save_text(text).unwrap();
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(displays, ["SaveSe", "Namae", "start1", "SaveBgm"]);
        assert_eq!(loaded.entries[0].kind, SaveKind::Float);
        assert_eq!(loaded.entries[1].kind, SaveKind::Str);
        assert_eq!(loaded.entries[2].kind, SaveKind::Int);
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[0]), "0.0");
        assert_eq!(style_indent(&loaded.style), None);
    }

    fn style_indent(style: &SaveStyle) -> Option<Vec<u8>> {
        style.indent.clone()
    }

    #[test]
    fn flattens_nested_and_arrays_skips_null() {
        let text = r#"{"player":{"gold":10,"alive":true,"bag":["sword",null,"shield"]}}"#;
        let loaded = load_save_text(text).unwrap();
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            ["player.gold", "player.alive", "player.bag[0]", "player.bag[2]"]
        );
        assert_eq!(loaded.entries[1].kind, SaveKind::Bool);
        assert_eq!(save_entry_bool(&loaded.root, &loaded.entries[1]), Some(true));
    }

    #[test]
    fn apply_edits_roundtrip_compact_preserves_order() {
        let text = r#"{"b":1,"a":2,"name":"x","v":0.0,"flag":false}"#;
        let mut loaded = load_save_text(text).unwrap();
        let by_display = |d: &str| {
            loaded
                .entries
                .iter()
                .find(|e| e.display == d)
                .unwrap()
                .clone()
        };
        apply_save_edits(
            &mut loaded.root,
            &[
                (by_display("b").path, SaveEdit::Int(99)),
                (by_display("name").path, SaveEdit::Str("héllo".into())),
                (by_display("v").path, SaveEdit::Float(0.75)),
                (by_display("flag").path, SaveEdit::Bool(true)),
            ],
        )
        .unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert_eq!(
            out,
            r#"{"b":99,"a":2,"name":"héllo","v":0.75,"flag":true}"#
        );
    }

    #[test]
    fn apply_edits_nested_array() {
        let mut loaded = load_save_text(r#"{"bag":[{"n":1},{"n":2}]}"#).unwrap();
        let entry = loaded.entries[1].clone();
        assert_eq!(entry.display, "bag[1].n");
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(7))]).unwrap();
        assert_eq!(
            serialize_save(&loaded.root, &loaded.style).unwrap(),
            r#"{"bag":[{"n":1},{"n":7}]}"#
        );
    }

    #[test]
    fn pretty_style_detects_indent_and_newline() {
        let text = "{\n    \"a\": 1,\n    \"b\": 2\n}\n";
        let mut loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent.as_deref(), Some(b"    ".as_slice()));
        assert!(loaded.style.trailing_newline);
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(5))]).unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert_eq!(out, "{\n    \"a\": 5,\n    \"b\": 2\n}\n");
    }

    #[test]
    fn compact_with_trailing_newline_stays_compact() {
        let text = "{\"a\":1,\"b\":0.0}\n";
        let loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent, None);
        assert!(loaded.style.trailing_newline);
        assert_eq!(serialize_save(&loaded.root, &loaded.style).unwrap(), text);
    }

    #[test]
    fn preserves_bom_crlf_and_float_spelling() {
        let text = "\u{feff}{\r\n\t\"a\": 1.5,\r\n\t\"b\": 0.0\r\n}\r\n";
        let mut loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent.as_deref(), Some(b"\t".as_slice()));
        assert!(loaded.style.crlf);
        assert!(loaded.style.bom);
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[0]), "1.5");
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[1]), "0.0");
        // Untouched floats keep their exact JSON spelling.
        assert_eq!(serialize_save(&loaded.root, &loaded.style).unwrap(), text);
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(7))]).unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert!(out.starts_with("\u{feff}{\r\n\t\"a\": 7,\r\n\t\"b\": 0.0\r\n}\r\n"));
    }

    #[test]
    fn parses_and_applies_unsigned_and_validates_numbers() {
        let mut loaded = load_save_text(
            r#"{"u":18446744073709551615,"i":-9223372036854775808,"f":1.5}"#,
        )
        .unwrap();
        assert_eq!(loaded.entries[0].kind, SaveKind::Int);
        let u = parse_save_edit(SaveKind::Int, "18446744073709551615").unwrap();
        let i = parse_save_edit(SaveKind::Int, "-9223372036854775808").unwrap();
        assert!(parse_save_edit(SaveKind::Int, "12x").is_err());
        assert!(parse_save_edit(SaveKind::Float, "NaN").is_err());
        apply_save_edits(&mut loaded.root, &[(loaded.entries[0].path.clone(), u)]).unwrap();
        apply_save_edits(&mut loaded.root, &[(loaded.entries[1].path.clone(), i)]).unwrap();
        assert_eq!(
            serialize_save(&loaded.root, &loaded.style).unwrap(),
            r#"{"u":18446744073709551615,"i":-9223372036854775808,"f":1.5}"#
        );
    }

    #[test]
    fn rejects_invalid_json_and_nonfinite() {
        assert!(load_save_text("{not json").is_err());
        let mut loaded = load_save_text(r#"{"v":1.0}"#).unwrap();
        let path = loaded.entries[0].path.clone();
        assert!(apply_save_edits(&mut loaded.root, &[(path, SaveEdit::Float(f64::INFINITY))]).is_err());
    }

    #[test]
    fn write_backs_up_and_rewrites() {
        let dir = std::env::temp_dir().join("mima-savefile-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("savedata1.json");
        std::fs::write(&path, r#"{"gold":1}"#).unwrap();
        let mut loaded = load_save_text(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(42))]).unwrap();
        write_save_file(&path, &loaded.root, &loaded.style).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"gold":42}"#);
        assert_eq!(
            std::fs::read_to_string(dir.join("savedata1.json.bak")).unwrap(),
            r#"{"gold":1}"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inserts_object_fields_in_order_and_array_items() {
        let mut root: Value =
            serde_json::from_str(r#"{"a":1,"list":[{"id":"x"},{"id":"y"}]}"#).unwrap();
        insert_save_value(
            &mut root,
            &[SaveKey::Key("b".into())],
            Value::Bool(true),
        )
        .unwrap();
        insert_save_value(
            &mut root,
            &[
                SaveKey::Key("list".into()),
                SaveKey::Index(2),
            ],
            serde_json::json!({"id": "new"}),
        )
        .unwrap();
        let text = serde_json::to_string(&root).unwrap();
        assert_eq!(text, r#"{"a":1,"list":[{"id":"x"},{"id":"y"},{"id":"new"}],"b":true}"#);

        // Duplicate field and out-of-range index are rejected.
        assert!(insert_save_value(
            &mut root,
            &[SaveKey::Key("a".into())],
            serde_json::json!(2),
        )
        .is_err());
        assert!(insert_save_value(
            &mut root,
            &[SaveKey::Key("list".into()), SaveKey::Index(9)],
            serde_json::json!({}),
        )
        .is_err());
        // Nested path lookup.
        let list = save_value_at(
            &root,
            &[SaveKey::Key("list".into())],
        )
        .unwrap();
        assert_eq!(list.as_array().unwrap().len(), 3);
    }


    #[test]
    fn rpgmaker_mv_path_loads_plain_and_compressed_and_writes_backup() {
        let dir = std::env::temp_dir().join(format!(
            "mima-rmm-savefile-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // Compressed character save.
        let original_root = serde_json::json!({
            "party": {
                "_gold": 50,
                "_actors": {"@c": 2, "@a": [1]},
                "@c": 1,
                "@": "Game_Party"
            }
        });
        let original_json = serde_json::to_string(&original_root).unwrap();
        let original_b64 = crate::lzstring::compress_to_base64(&original_json);
        let path = dir.join("file1.rpgsave");
        std::fs::write(&path, &original_b64).unwrap();
        let mut loaded = load_save_path(&path).unwrap();
        assert_eq!(loaded.format, SaveFormat::RpgMakerMv);
        assert_eq!(
            loaded
                .entries
                .iter()
                .map(|e| e.display.as_str())
                .collect::<Vec<_>>(),
            ["party._gold", "party._actors[0]"]
        );
        let gold = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(gold.path, SaveEdit::Int(51))]).unwrap();
        write_loaded_save_file(&path, &loaded.root, &loaded.style, &loaded.format).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("file1.rpgsave.bak")).unwrap(),
            original_b64
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        let saved_json = crate::lzstring::decompress_from_base64(&saved).unwrap();
        assert!(saved_json.contains(r#""_gold":51"#));
        assert!(saved_json.contains(r#""@c":2"#));
        let reloaded = load_save_path(&path).unwrap();
        assert_eq!(reloaded.format, SaveFormat::RpgMakerMv);
        assert_eq!(save_entry_text(&reloaded.root, &reloaded.entries[0]), "51");

        // Plain JSON global/config saves also use `.rpgsave`.
        let global_path = dir.join("global.rpgsave");
        std::fs::write(&global_path, r#"[null,{"title":"Test","playtime":"01:00"}]"#).unwrap();
        let global = load_save_path(&global_path).unwrap();
        assert_eq!(global.format, SaveFormat::RpgMakerMv);
        assert_eq!(
            global
                .entries
                .iter()
                .map(|e| e.display.as_str())
                .collect::<Vec<_>>(),
            ["[1].title", "[1].playtime"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rpgmaker_mv_lzjson_loads_hides_metadata_and_roundtrips() {
        let root = serde_json::json!({
            "party": {
                "_gold": 100,
                "_actors": {"@c": 2, "@a": [1, 2]},
                "@c": 1,
                "@": "Game_Party"
            },
            "system": {"_saveCount": 3, "@c": 3, "@": "Game_System"}
        });
        let json = serde_json::to_string(&root).unwrap();
        let b64 = crate::lzstring::compress_to_base64(&json);
        let mut loaded = load_save_bytes(b64.as_bytes()).unwrap();
        assert_eq!(loaded.format, SaveFormat::RpgMakerMv);
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec!["party._gold", "party._actors[0]", "party._actors[1]", "system._saveCount"]
        );
        let gold = loaded
            .entries
            .iter()
            .find(|e| e.display == "party._gold")
            .unwrap()
            .clone();
        assert_eq!(save_entry_text(&loaded.root, &gold), "100");
        apply_save_edits(&mut loaded.root, &[(gold.path.clone(), SaveEdit::Int(999))]).unwrap();
        // Array wrappers are transparent for inserts too.
        insert_save_value(
            &mut loaded.root,
            &[SaveKey::Key("party".into()), SaveKey::Key("_actors".into()), SaveKey::Index(2)],
            Value::from(3),
        )
        .unwrap();
        let bytes = serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format).unwrap();
        let reloaded = load_save_bytes(&bytes).unwrap();
        let displays: Vec<&str> = reloaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec![
                "party._gold",
                "party._actors[0]",
                "party._actors[1]",
                "party._actors[2]",
                "system._saveCount"
            ]
        );
        let gold = reloaded.entries.iter().find(|e| e.display == "party._gold").unwrap();
        assert_eq!(save_entry_text(&reloaded.root, gold), "999");
        let actors = save_value_at(&reloaded.root, &[SaveKey::Key("party".into()), SaveKey::Key("_actors".into())]).unwrap();
        assert_eq!(actors, &serde_json::json!([1, 2, 3]));
        // JsonEx metadata must be preserved in the raw tree.
        let party = reloaded.root.get("party").unwrap();
        assert_eq!(party.get("@c").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(party.get("@").and_then(|v| v.as_str()), Some("Game_Party"));
        assert_eq!(party.get("_actors").unwrap().get("@c").and_then(|v| v.as_u64()), Some(2));
    }

}
