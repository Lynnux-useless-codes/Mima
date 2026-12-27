#[cfg(test)]
mod unreal_save_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hash_matches_easy_multisave_hmac() {
        let h = hash_bytes(b"abc");
        let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "a3c8f028de09b860058746fdfb9238e0f54f075e271db4c8735e90b45de4d6aa"
        );
    }

    fn sample_meta() -> UnrealSaveMeta {
        let int_prop = UnrealProperty {
            name: "Money".into(),
            type_name: "IntProperty".into(),
            index: 0,
            property_guid: None,
            kind: UnrealKind::Int32,
        };
        let struct_prop = UnrealProperty {
            name: "SaveData".into(),
            type_name: "StructProperty".into(),
            index: 0,
            property_guid: None,
            kind: UnrealKind::Struct {
                name: "AVCSaveData".into(),
                guid: [0u8; 16],
                body: UnrealStructBody::Properties(vec![
                    int_prop.clone(),
                    UnrealProperty {
                        name: "Name".into(),
                        type_name: "StrProperty".into(),
                        index: 0,
                        property_guid: None,
                        kind: UnrealKind::Str,
                    },
                ]),
            },
        };
        UnrealSaveMeta {
            block_marker: BLOCK_MARKER,
            block_size: 131_072,
            compression_flag: 3,
            root: vec![
                int_prop,
                UnrealProperty {
                    name: "Title".into(),
                    type_name: "StrProperty".into(),
                    index: 0,
                    property_guid: None,
                    kind: UnrealKind::Str,
                },
                struct_prop,
            ],
        }
    }

    #[test]
    fn serialize_and_reload_unreal_save() {
        let meta = sample_meta();
        let root = json!({
            "Money": 1234,
            "Title": "テスト",
            "SaveData": {"Money": 7, "Name": "Yuuka"}
        });
        let bytes = serialize(&root, &meta).unwrap();
        assert!(is_unreal_save(&bytes));
        let loaded = load_save(&bytes).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::Unreal(_)));
        assert_eq!(loaded.root, root);
        assert!(loaded.entries.iter().any(|e| e.display == "SaveData.Money"));
    }

    #[test]
    fn edited_int_roundtrips_through_save_binary() {
        let meta = sample_meta();
        let mut root = json!({
            "Money": 1234,
            "Title": "Test",
            "SaveData": {"Money": 7, "Name": "Yuuka"}
        });
        root["SaveData"]["Money"] = json!(999);
        let bytes = serialize(&root, &meta).unwrap();
        let loaded = load_save(&bytes).unwrap();
        assert_eq!(loaded.root["SaveData"]["Money"], 999);
    }

    #[test]
    fn writes_save_and_updates_sibling_hash() {
        let dir = std::env::temp_dir().join(format!(
            "mima-unreal-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Slot.sav");
        let hash_path = dir.join("Slot.hash");
        std::fs::write(&hash_path, [0u8; 32]).unwrap();
        let meta = sample_meta();
        let root = json!({
            "Money": 1,
            "Title": "A",
            "SaveData": {"Money": 2, "Name": "B"}
        });
        let style = crate::savefile::SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        };
        let format = crate::savefile::SaveFormat::Unreal(meta);
        crate::savefile::write_loaded_save_file(&path, &root, &style, &format)
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let hash = std::fs::read(&hash_path).unwrap();
        assert_eq!(hash, hash_bytes(&bytes));
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        assert_eq!(loaded.root, root);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
