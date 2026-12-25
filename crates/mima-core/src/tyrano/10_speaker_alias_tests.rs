#[cfg(test)]
mod speaker_alias_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-alias-{name}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn insert_asar_file(node: &mut Value, parts: &[&str], size: usize, offset: u64) {
        if parts.len() == 1 {
            if node.get("files").is_none() {
                node["files"] = serde_json::json!({});
            }
            node["files"][parts[0]] =
                serde_json::json!({"size": size, "offset": offset.to_string()});
            return;
        }
        if node.get("files").is_none() {
            node["files"] = serde_json::json!({});
        }
        let files = node["files"].as_object_mut().unwrap();
        if !files.contains_key(parts[0]) {
            files.insert(parts[0].to_string(), serde_json::json!({"files": {}}));
        }
        let child = files.get_mut(parts[0]).unwrap();
        insert_asar_file(child, &parts[1..], size, offset);
    }

    fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut header = serde_json::json!({"files": {}});
        let mut data = Vec::new();
        for (path, bytes) in files {
            let parts: Vec<&str> = path.split('/').collect();
            insert_asar_file(&mut header, &parts, bytes.len(), data.len() as u64);
            data.extend_from_slice(bytes);
        }
        let json = serde_json::to_vec(&header).unwrap();
        let padded = (8 + json.len() + 3) & !3;
        let header_size = padded as u32;
        let mut out = Vec::new();
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&(header_size - 4).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        out.resize(8 + padded, 0);
        out.extend_from_slice(&data);
        out
    }

    fn scenario() -> &'static str {
        "[chara_new name=\"name_tanaka\" jname=\"【田中さん】\"]\n#【田中さん】\nこんにちは。\n"
    }

    fn write_fixture(root: &Path, with_lang_support: bool) -> Vec<u8> {
        let mut files: Vec<(&str, &[u8])> = vec![(
            "data/scenario/first.ks",
            scenario().as_bytes(),
        )];
        if with_lang_support {
            files.push((
                "index.html",
                br#"<input type="hidden" id="first_scenario_file" value="first.ks">"#,
            ));
            files.push((
                "tyrano/plugins/kag/kag.js",
                b"convertLang loadLang data/others/lang",
            ));
            files.push((
                "tyrano/plugins/kag/kag.tag_system.js",
                b"tyrano.plugin.kag.tag.lang_set = {};",
            ));
        }
        let bytes = build_asar(&files);
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.asar"), &bytes).unwrap();
        bytes
    }

    fn alias_translations(root: &Path) -> Vec<(String, String)> {
        let table = extract_tyrano(root).unwrap();
        let jname = table
            .strings
            .iter()
            .find(|s| s.source == "【田中さん】")
            .unwrap()
            .key
            .clone();
        let text = table
            .strings
            .iter()
            .find(|s| s.source == "こんにちは。")
            .unwrap()
            .key
            .clone();
        vec![
            (jname, "Ms. Tanaka".to_string()),
            (text, "Hello.".to_string()),
        ]
    }

    #[test]
    fn direct_apply_rewrites_speaker_alias_to_chara_id() {
        let root = temp_root("direct");
        let backup = temp_root("direct-backup");
        let original = write_fixture(&root, false);
        let translations = alias_translations(&root);
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 2);
        let script = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&script);
        assert!(text.contains("jname=\"Ms. Tanaka\""));
        assert!(text.contains("#name_tanaka"));
        assert!(!text.contains("#【田中さん】"));
        assert!(text.contains("Hello."));
        let again = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn lang_pack_maps_original_jname_aliases_and_chara_ids() {
        let root = temp_root("lang");
        let backup = temp_root("lang-backup");
        let original = write_fixture(&root, true);
        let translations = alias_translations(&root);
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 2);
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/others/lang/mima.json",
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["charas"]["name_tanaka"], "Ms. Tanaka");
        assert_eq!(json["charas"]["【田中さん】"], "Ms. Tanaka");
        assert_eq!(
            json["scenes"]["first.ks"]["tag"]["chara_new"]["jname"]["【田中さん】"],
            "Ms. Tanaka"
        );
        let script = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&script);
        assert!(text.contains("#【田中さん】"));
        assert!(text.contains("jname=\"【田中さん】\""));
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
