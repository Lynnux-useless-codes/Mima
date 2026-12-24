#[cfg(test)]
mod tests {
    use super::*;
    use crate::savefile::{SaveEdit, SaveKey};

    fn es3_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/dlsitegames/elenastory",
        )
    }

    fn sample_json() -> &'static str {
        r#"{"gold":{"__type":"int","value":0},"obj":{"__type":"Foo,Assembly-CSharp","value":{"name":"a\/b","flags":[true,false,true]}},"dict":{"__type":"System.Collections.Generic.Dictionary`2[[System.Int32, mscorlib]],mscorlib","value":{123:{"__type":"int","value":5},-7:{"__type":"bool","value":true}}}}"#
    }

    #[test]
    fn es3_plain_numeric_keys_roundtrip_and_edit() {
        let text = sample_json();
        let bytes = text.as_bytes();
        assert!(looks_like_es3_bytes(bytes));
        let loaded = load_save(bytes).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["obj"]["value"]["name"], "a/b");
        assert_eq!(loaded.root["dict"]["value"]["123"]["value"], 5);
        // __type metadata is hidden from editable entries.
        assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
        assert!(loaded.entries.iter().any(|e| e.display == "gold.value"));
        assert!(loaded.entries.iter().any(|e| e.display == "dict.value.-7.value"));

        let meta = match &loaded.format {
            SaveFormat::Es3(meta) => meta.clone(),
            _ => unreachable!(),
        };
        // Unchanged returns the exact original bytes.
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), bytes);
        // Edited output keeps bare integer keys and slash escaping.
        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(777);
        root["dict"]["value"]["123"]["value"] = Value::from(888);
        root["obj"]["value"]["flags"][1] = Value::Bool(true);
        let out = serialize(&meta, &root).unwrap();
        let out_text = String::from_utf8(out.clone()).unwrap();
        assert!(out_text.contains(r#""name":"a\/b""#), "{out_text}");
        assert!(out_text.contains("{123:"), "{out_text}");
        assert!(out_text.contains(",-7:"), "{out_text}");
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["gold"]["value"], 777);
        assert_eq!(back.root["dict"]["value"]["123"]["value"], 888);
        assert_eq!(back.root["obj"]["value"]["flags"][1], true);
    }

    #[test]
    fn es3_compressed_and_encrypted_roundtrip() {
        let text = sample_json().as_bytes();
        let gz = gzip_compress(text).unwrap();
        let loaded = load_save(&gz).unwrap();
        let meta = match &loaded.format {
            SaveFormat::Es3(m) => m.clone(),
            _ => unreachable!(),
        };
        assert!(meta.compressed && !meta.encrypted);
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), gz);
        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(42);
        let out = serialize(&meta, &root).unwrap();
        assert!(out.starts_with(&[0x1f, 0x8b]));
        assert_eq!(load_save(&out).unwrap().root["gold"]["value"], 42);

        let enc = encrypt_es3(&gz, "password").unwrap();
        assert_ne!(enc, gz);
        let loaded = load_save(&enc).unwrap();
        let meta = match &loaded.format {
            SaveFormat::Es3(m) => m.clone(),
            _ => unreachable!(),
        };
        assert!(meta.compressed && meta.encrypted);
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), enc);
        let mut root = loaded.root.clone();
        root["obj"]["value"]["name"] = Value::String("x/y".into());
        let out = serialize(&meta, &root).unwrap();
        assert_ne!(out, enc);
        assert_eq!(out.len() % 16, 0);
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["obj"]["value"]["name"], "x/y");
        // Wrong envelope data is rejected.
        let mut bad = enc.clone();
        bad[20] ^= 0x55;
        assert!(load_save(&bad).is_err());
    }

    #[test]
    fn es3_externally_encrypted_fixture_decrypts_and_edits() {
        let bytes = include_bytes!("../../tests/fixtures/es3_sample.es3").to_vec();
        let loaded = load_save(&bytes).unwrap();
        let SaveFormat::Es3(meta) = &loaded.format else {
            panic!("expected ES3 format");
        };
        assert!(meta.encrypted && meta.compressed);
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["obj"]["value"]["name"], "a/b");
        assert_eq!(loaded.root["dict"]["value"]["-7"]["value"], true);
        assert_eq!(serialize(meta, &loaded.root).unwrap(), bytes);

        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(321);
        root["dict"]["value"]["123"]["value"] = Value::from(654);
        let out = serialize(meta, &root).unwrap();
        assert_ne!(out, bytes);
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["gold"]["value"], 321);
        assert_eq!(back.root["dict"]["value"]["123"]["value"], 654);
        let text = String::from_utf8(gzip_decompress(&decrypt_es3(&out, "password").unwrap()).unwrap()).unwrap();
        assert!(text.contains("{123:"));
        assert!(text.contains(",-7:"));
        assert!(text.contains(r#""name":"a\/b""#));
    }

    #[test]
    fn real_elenas_story_es3_load_edit_and_roundtrip() {
        let path = es3_dir().join("SaveFile.es3");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        let SaveFormat::Es3(meta) = &loaded.format else {
            panic!("expected ES3 format");
        };
        assert!(meta.encrypted && meta.compressed);
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["exp"]["value"], 0);
        assert_eq!(loaded.root["PCLastMapKey"]["value"], 104);
        assert!(loaded.entries.iter().any(|e| e.display == "gold.value"));
        assert!(loaded.entries.iter().any(|e| e.display == "PCLastPositionKey.value.x"));
        assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
        assert_eq!(
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap(),
            original
        );

        let mut edited = loaded.root.clone();
        edited["gold"]["value"] = Value::from(12345);
        edited["exp"]["value"] = Value::from(678);
        edited["PCLastPositionKey"]["value"]["x"] = Value::from(111);
        edited["isQuest2End"]["value"] = Value::Bool(true);
        // A numeric dictionary entry under defaultDialgues2.
        edited["defaultDialgues2"]["value"]["110001"][2] = Value::Bool(true);
        let bytes = crate::savefile::serialize_loaded_save(&edited, &loaded.style, &loaded.format)
            .unwrap();
        assert_ne!(bytes, original);
        let back = load_save(&bytes).unwrap();
        assert_eq!(back.root["gold"]["value"], 12345);
        assert_eq!(back.root["exp"]["value"], 678);
        assert_eq!(back.root["PCLastPositionKey"]["value"]["x"], 111);
        assert_eq!(back.root["isQuest2End"]["value"], true);
        assert_eq!(back.root["defaultDialgues2"]["value"]["110001"][2], true);
        assert_eq!(back.root["SteamQuestData"]["value"]["currentIndex"], 0);

        // File API writes a .bak and reloads with edits intact.
        let dir = std::env::temp_dir().join(format!("mima-es3-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("SaveFile.es3");
        std::fs::write(&target, &original).unwrap();
        crate::savefile::write_loaded_save_file(
            &target,
            &edited,
            &loaded.style,
            &loaded.format,
        )
        .unwrap();
        assert_eq!(std::fs::read(dir.join("SaveFile.es3.bak")).unwrap(), original);
        let reloaded = crate::savefile::load_save_path(&target).unwrap();
        assert_eq!(reloaded.root["gold"]["value"], 12345);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_elenas_story_second_save_roundtrips() {
        let path = es3_dir().join("SaveFile_1.es3");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap(),
            original
        );
    }

    #[test]
    fn real_ntrhouse_txt_es3_files_load_and_roundtrip() {
        let dir = std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/KeganiLab/NtrHouse/Save",
        );
        let Ok(rd) = std::fs::read_dir(&dir) else { return; };
        let mut seen = 0;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let loaded = crate::savefile::load_save_path(&path)
                .unwrap_or_else(|e| panic!("{:?}: {e}", path));
            assert!(matches!(loaded.format, SaveFormat::Es3(_)), "{:?}", path);
            assert!(!loaded.entries.is_empty(), "{:?}", path);
            assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
            let out = crate::savefile::serialize_loaded_save(
                &loaded.root,
                &loaded.style,
                &loaded.format,
            )
            .unwrap();
            assert_eq!(out, bytes, "unedited roundtrip {:?}", path);
            if path.file_name().and_then(|n| n.to_str()) == Some("Save1.txt") {
                assert_eq!(loaded.root["MainProgress"]["value"], 210);
                assert_eq!(loaded.root["CurrentGold"]["value"], 665);
                let mut edited = loaded.root.clone();
                edited["MainProgress"]["value"] = Value::from(999);
                edited["CurrentGold"]["value"] = Value::from(12345);
                let out = crate::savefile::serialize_loaded_save(
                    &edited,
                    &loaded.style,
                    &loaded.format,
                )
                .unwrap();
                let back = crate::savefile::load_save_bytes(&out);
                // load_save_bytes content detection works for ES3 JSON too.
                let back = back.unwrap();
                assert_eq!(back.root["MainProgress"]["value"], 999);
                assert_eq!(back.root["CurrentGold"]["value"], 12345);
            }
            seen += 1;
        }
        if seen > 0 {
            assert!(seen >= 5);
        }
    }

    #[test]
    fn es3_entries_support_apply_save_edits() {
        // Ensure the generic edit path works and doesn't alter wrapper metadata.
        let bytes = sample_json().as_bytes().to_vec();
        let mut loaded = load_save(&bytes).unwrap();
        let entry = loaded
            .entries
            .iter()
            .find(|e| e.display == "gold.value")
            .unwrap()
            .clone();
        crate::savefile::apply_save_edits(
            &mut loaded.root,
            &[(entry.path.clone(), SaveEdit::Int(55))],
        )
        .unwrap();
        assert_eq!(
            crate::savefile::save_entry_text(&loaded.root, &entry),
            "55"
        );
        let _ = SaveKey::Key("x".into());
        let out =
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap();
        assert_eq!(load_save(&out).unwrap().root["gold"]["value"], 55);
    }
}
