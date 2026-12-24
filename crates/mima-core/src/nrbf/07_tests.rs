#[cfg(test)]
mod tests {
    use super::*;

    const BAG_FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/nrbf_bag.bin");

    fn gacha_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/CummyStudio/GachaCummy/Tokii",
        )
    }

    #[test]
    fn nrbf_net_fixture_parses_primitives_and_preserves_roundtrip() {
        let bytes = BAG_FIXTURE.to_vec();
        assert!(looks_like_nrbf_save(&bytes));
        let loaded = crate::savefile::load_save_bytes(&bytes).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
        let r = &loaded.root;
        assert_eq!(r["b"], true);
        assert_eq!(r["by"], 7);
        assert_eq!(r["c"], "é");
        assert_eq!(r["dec"], "12.345");
        assert_eq!(r["d"], 1.25);
        assert_eq!(r["i16"], -123);
        assert_eq!(r["i32"], 123456);
        assert_eq!(r["i64"], -9876543210i64);
        assert_eq!(r["sb"], -5);
        assert_eq!(r["f"], 2.5);
        assert_eq!(r["ts"], 123456789);
        assert_eq!(r["dt"], 5249686018427387904i64);
        assert_eq!(r["u16"], 65000);
        assert_eq!(r["u32"], 4000000000u64);
        assert_eq!(r["u64"], 1234567890123u64);
        assert_eq!(r["s"], "héllo");
        assert!(r["nullable"].is_null());
        assert_eq!(r["nullable2"], 42);
        assert_eq!(r["ints"], serde_json::json!([1, 2, 3]));
        assert_eq!(r["strs"], serde_json::json!(["a", null, "c"]));
        assert_eq!(r["list"], serde_json::json!([5, 6, 7]));
        assert_eq!(r["slist"], serde_json::json!(["x", "y"]));
        assert!(r["child"].is_null());
        assert_eq!(r["color"], 7);
        assert_eq!(r["boxedInt"], 99);
        assert_eq!(r["sharedA"], r["sharedB"]);

        let entries = &loaded.entries;
        assert!(entries.iter().any(|e| e.display == "u64" && e.kind == crate::savefile::SaveKind::Int));
        assert!(entries.iter().any(|e| e.display == "f" && e.kind == crate::savefile::SaveKind::Float));
        assert!(entries.iter().any(|e| e.display == "s" && e.kind == crate::savefile::SaveKind::Str));

        let same = crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
            .unwrap();
        assert_eq!(same, bytes);
        // Direct .NET stream round-trip is byte-exact too.
        let meta = NrbfSaveMeta {
            original_bytes: bytes,
        };
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), same);
    }

    #[test]
    fn nrbf_net_fixture_edit_roundtrip_preserves_types_and_aliases() {
        let bytes = BAG_FIXTURE.to_vec();
        let loaded = load_save(&bytes).unwrap();
        let mut root = loaded.root.clone();
        root["b"] = Value::Bool(false);
        root["by"] = Value::from(9);
        root["c"] = Value::String("z".into());
        root["dec"] = Value::String("99.5".into());
        root["d"] = Value::from(3.5);
        root["i16"] = Value::from(-5);
        root["i32"] = Value::from(55);
        root["i64"] = Value::from(-5000000000i64);
        root["sb"] = Value::from(-9);
        root["f"] = Value::from(1.5);
        root["ts"] = Value::from(777);
        root["dt"] = Value::from(888);
        root["u16"] = Value::from(65535);
        root["u32"] = Value::from(4294967295u64);
        root["u64"] = Value::from(18446744073709551615u64);
        root["s"] = Value::String("wörld".into());
        root["nullable2"] = Value::from(43);
        root["ints"][1] = Value::from(22);
        // Replacing a null array element with a real value.
        root["strs"][1] = Value::String("b".into());
        root["list"][0] = Value::from(50);
        root["list"].as_array_mut().unwrap().push(Value::from(8));
        root["slist"][1] = Value::String("Y".into());
        root["slist"].as_array_mut().unwrap().push(Value::String("z".into()));
        root["color"] = Value::from(1);
        root["boxedInt"] = Value::from(100);
        // sharedA and sharedB are the same object; editing one path updates both.
        root["sharedA"]["value"] = Value::from(77);

        let meta = NrbfSaveMeta {
            original_bytes: bytes,
        };
        let out = serialize(&meta, &root).unwrap();
        assert!(looks_like_nrbf_save(&out));
        let back = load_save(&out).unwrap();
        let r = &back.root;
        assert_eq!(r["b"], false);
        assert_eq!(r["by"], 9);
        assert_eq!(r["c"], "z");
        assert_eq!(r["dec"], "99.5");
        assert_eq!(r["d"], 3.5);
        assert_eq!(r["i16"], -5);
        assert_eq!(r["i32"], 55);
        assert_eq!(r["i64"], -5000000000i64);
        assert_eq!(r["sb"], -9);
        assert_eq!(r["f"], 1.5);
        assert_eq!(r["ts"], 777);
        assert_eq!(r["dt"], 888);
        assert_eq!(r["u16"], 65535);
        assert_eq!(r["u32"], 4294967295u64);
        assert_eq!(r["u64"], 18446744073709551615u64);
        assert_eq!(r["s"], "wörld");
        assert!(r["nullable"].is_null());
        assert_eq!(r["nullable2"], 43);
        assert_eq!(r["ints"], serde_json::json!([1, 22, 3]));
        assert_eq!(r["strs"], serde_json::json!(["a", "b", "c"]));
        assert_eq!(r["list"], serde_json::json!([50, 6, 7, 8]));
        assert_eq!(r["slist"], serde_json::json!(["x", "Y", "z"]));
        assert_eq!(r["color"], 1);
        assert_eq!(r["boxedInt"], 100);
        assert_eq!(r["sharedA"]["value"], 77);
        assert_eq!(r["sharedB"]["value"], 77);
    }

    #[test]
    fn nrbf_rejects_invalid_and_unsupported_edits() {
        let bytes = BAG_FIXTURE.to_vec();
        let loaded = load_save(&bytes).unwrap();
        assert!(!looks_like_nrbf_save(b"{\"gold\":1}"));
        assert!(load_save(b"{\"gold\":1}").is_err());
        assert!(load_save(b"not a .NET save").is_err());

        let meta = NrbfSaveMeta {
            original_bytes: bytes.clone(),
        };
        // Unknown fields cannot be added to fixed .NET classes.
        let mut root = loaded.root.clone();
        root["newField"] = Value::from(1);
        let err = serialize(&meta, &root).unwrap_err();
        assert!(err.contains("newField"), "{err}");
        // Removing List elements is rejected.
        let mut root = loaded.root.clone();
        root["list"].as_array_mut().unwrap().pop();
        assert!(serialize(&meta, &root).is_err());
        // UInt64 overflow is rejected.
        let mut root = loaded.root.clone();
        root["u64"] = Value::from("bad");
        assert!(serialize(&meta, &root).is_err());
        // Invalid char rejected before touching bytes.
        let mut root = loaded.root.clone();
        root["c"] = Value::String("ab".into());
        assert!(serialize(&meta, &root).is_err());
        // Original bytes remain usable after failed serialize attempts.
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), bytes);
    }

    #[test]
    fn real_gacha_files_load_and_roundtrip_byte_exact() {
        let Ok(rd) = std::fs::read_dir(gacha_dir()) else { return; };
        let mut seen = 0;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("sav") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let loaded = crate::savefile::load_save_path(&path)
                .unwrap_or_else(|e| panic!("{:?}: {e}", path));
            assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
            assert!(loaded.entries.len() > 49_000);
            let out =
                crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                    .unwrap();
            assert_eq!(out, bytes, "unedited roundtrip {:?}", path);
            seen += 1;
        }
        if seen > 0 {
            assert!(seen >= 10);
        }
    }

    #[test]
    fn real_gacha_edit_roundtrip_and_alias_preservation() {
        let path = gacha_dir().join("Autosave_0.sav");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
        assert!(loaded.entries.len() > 50_000);
        assert_eq!(loaded.root["gold"], 290);
        assert_eq!(loaded.root["player"]["day"], 32);
        assert_eq!(loaded.root["player"]["timeOfTheDay"], 0);

        let mut edited = loaded.root.clone();
        edited["gold"] = Value::from(987654);
        edited["player"]["day"] = Value::from(321);
        edited["player"]["timeOfTheDay"] = Value::from(1);
        edited["player"]["isAutoUniqueAction"] = Value::Bool(true);
        edited["items"][0]["rarity"] = Value::from(5);
        edited["items"][0]["increaseStats"]["pAttack"] = Value::from(456.75);
        edited["items"][0]["equipableItemData"]["name"] = Value::String("Edited Robes".into());
        edited["materials"][0]["count"] = Value::from(4321);
        // Tamamo is shared by characters[3] and partyCharacters[2].
        edited["characters"][3]["level"] = Value::from(77);
        edited["flags"][0] = Value::String("[editedFlag]".into());
        edited["flags"]
            .as_array_mut()
            .unwrap()
            .push(Value::String("[addedFlag]".into()));
        // List<int> item edit and append.
        edited["player"]["completedQuests"][0] = Value::from(4242);
        edited["player"]["favoriteMaterials"]
            .as_array_mut()
            .unwrap()
            .push(Value::from(9999));
        edited["partyPresets"][0]["partyName"] = Value::String("Edited Group".into());

        let bytes = crate::savefile::serialize_loaded_save(&edited, &loaded.style, &loaded.format)
            .unwrap();
        assert_ne!(bytes, original);
        assert!(looks_like_nrbf_save(&bytes));
        let reloaded = load_save(&bytes).unwrap();
        let r = &reloaded.root;
        assert_eq!(r["gold"], 987654);
        assert_eq!(r["player"]["day"], 321);
        assert_eq!(r["player"]["timeOfTheDay"], 1);
        assert_eq!(r["player"]["isAutoUniqueAction"], true);
        assert_eq!(r["items"][0]["rarity"], 5);
        assert_eq!(r["items"][0]["increaseStats"]["pAttack"], 456.75);
        assert_eq!(r["items"][0]["equipableItemData"]["name"], "Edited Robes");
        assert_eq!(r["materials"][0]["count"], 4321);
        assert_eq!(r["characters"][3]["level"], 77);
        assert_eq!(r["partyCharacters"][2]["level"], 77);
        assert_eq!(r["flags"][0], "[editedFlag]");
        assert_eq!(r["flags"].as_array().unwrap().len(), 60);
        assert_eq!(r["flags"][59], "[addedFlag]");
        assert_eq!(r["player"]["completedQuests"][0], 4242);
        assert_eq!(r["player"]["favoriteMaterials"].as_array().unwrap().len(), 2);
        assert_eq!(r["player"]["favoriteMaterials"][1], 9999);
        assert_eq!(r["partyPresets"][0]["partyName"], "Edited Group");
        // Unchanged fields and list capacities/nulls survive.
        assert_eq!(r["story"], Value::Null);
        assert_eq!(r["characters"][0]["_characterName"], "Tokii");
        assert_eq!(r["items"].as_array().unwrap().len(), 73);
        assert_eq!(r["partyPresets"].as_array().unwrap().len(), 5);

        // Editing through the public file API keeps a .bak and reloads.
        let dir = std::env::temp_dir().join(format!("mima-nrbf-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("Auto_test.sav");
        std::fs::write(&target, &original).unwrap();
        crate::savefile::write_loaded_save_file(
            &target,
            &edited,
            &loaded.style,
            &loaded.format,
        )
        .unwrap();
        assert_eq!(std::fs::read(dir.join("Auto_test.sav.bak")).unwrap(), original);
        let back = crate::savefile::load_save_path(&target).unwrap();
        assert_eq!(back.root["gold"], 987654);
        assert_eq!(back.root["partyCharacters"][2]["level"], 77);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
