#[cfg(test)]
mod lang_tests {
    use super::*;
    use serde_json::Value;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-lang-{name}-{}-{}",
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

    #[test]
    fn extracts_and_applies_tyrano_lang_messages() {
        let root = temp_root("asar");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        let lang = concat!(
            "window.tyrano_lang={\"word\":{",
            "\"save_file_violation_1\":\"セーブデータの移動を検知しました。\",",
            "\"error\":\"エラーが発生しました\",",
            "\"tag\":\"タグ\"},\"novel\":{\"error_occurred\":\"error occurred\"}};"
        );
        let ks = "こんにちは。\n";
        let original = build_asar(&[
            ("package.json", br#"{"name":"tyranogame"}"#),
            ("tyrano/tyrano.js", b"// tyrano"),
            ("tyrano/lang.js", lang.as_bytes()),
            ("data/scenario/a.ks", ks.as_bytes()),
            ("data/image/keep.bin", b"\x00binary\xff"),
        ]);
        std::fs::write(&archive, &original).unwrap();
        let backup = temp_root("backup");

        let table = extract_tyrano(&root).unwrap();
        let item = table
            .strings
            .iter()
            .find(|s| s.key.ends_with("#lang:word:save_file_violation_1"))
            .unwrap();
        assert_eq!(item.source, "セーブデータの移動を検知しました。");
        assert!(table
            .strings
            .iter()
            .any(|s| s.key.ends_with("#lang:word:tag")));
        assert!(!table.strings.iter().any(|s| s.source == "error occurred"));

        let report = apply_tyrano(
            &root,
            &[(
                item.key.clone(),
                "Save data transfer detected \"quoted\".".to_string(),
            )],
            &backup,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(report.files, 1);
        let changed = read_archive_entry_bytes(
            &root,
            "resources/app.asar/tyrano/lang.js",
        )
        .unwrap();
        let text = String::from_utf8(changed).unwrap();
        assert!(text.starts_with("window.tyrano_lang={"));
        assert!(text.ends_with("};"));
        let start = text.find('{').unwrap();
        let end = text.rfind('}').unwrap() + 1;
        let parsed: Value = serde_json::from_str(&text[start..end]).unwrap();
        assert_eq!(
            parsed["word"]["save_file_violation_1"],
            "Save data transfer detected \"quoted\"."
        );
        assert_eq!(parsed["word"]["error"], "エラーが発生しました");
        assert_eq!(parsed["novel"]["error_occurred"], "error occurred");
        let ks_after = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/a.ks",
        )
        .unwrap();
        assert_eq!(ks_after, ks.as_bytes());
        let keep = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/image/keep.bin",
        )
        .unwrap();
        assert_eq!(keep, b"\x00binary\xff");

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn fits_overflowing_tyrano_dialogue_and_is_idempotent() {
        let root = temp_root("fit");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        let config = concat!(
            "// test config\n;defaultFontSize=32\n;defaultLineSpacing=4\n",
            ";marginL=8\n;marginR=8\n;userFace=MissingFont\n"
        );
        let window = concat!(
            "[position width=1000 height=160 top=496 left=140 ]\n",
            "[position page=fore margint=40 marginl=100 marginr=100 marginb=20 ]\n",
        );
        let ks = "これはテストです。\n";
        std::fs::write(
            &archive,
            build_asar(&[
                ("data/system/Config.tjs", config.as_bytes()),
                (
                    "data/scenario/system/message_window.ks",
                    window.as_bytes(),
                ),
                ("data/scenario/a.ks", ks.as_bytes()),
            ]),
        )
        .unwrap();
        let backup = temp_root("fit-backup");
        let table = extract_tyrano(&root).unwrap();
        let key = table.strings[0].key.clone();
        let long = "This is an extremely long translated dialogue line that will definitely overflow the small two-line TyranoScript message window width.";
        apply_tyrano(&root, &[(key.clone(), long.to_string())], &backup).unwrap();
        let changed = read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks")
            .unwrap();
        let text = String::from_utf8(changed).unwrap();
        let line = text.lines().next().unwrap();
        assert!(line.starts_with("[font size="), "{line}");
        assert!(line.ends_with("[font size=32]"), "{line}");
        assert!(line.contains(long), "{line}");

        // Re-applying must not stack duplicate size tags.
        apply_tyrano(&root, &[(key, long.to_string())], &backup).unwrap();
        let again = read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks")
            .unwrap();
        let text2 = String::from_utf8(again).unwrap();
        let line2 = text2.lines().next().unwrap();
        assert_eq!(line2.matches("[font size=").count(), 2, "{line2}");
        assert_eq!(line2, line);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn shrinks_fixed_position_ptext_to_its_original_footprint() {
        let root = temp_root("ptext");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        let config = concat!(
            ";defaultFontSize=32\n;defaultLineSpacing=4\n",
            ";marginL=8\n;marginR=8\n;userFace=MissingFont\n"
        );
        let window = "[position width=1000 height=160 top=496 left=140 ]\n";
        let ks = concat!(
            "[ptext layer=\"9\" x=\"228\" y=\"672\" size=\"36\" ",
            "text=\"体力\u{3000}\u{3000}\u{3000}／\" face=\"UビューDB\" ]\n",
        );
        std::fs::write(
            &archive,
            build_asar(&[
                ("data/system/Config.tjs", config.as_bytes()),
                (
                    "data/scenario/system/message_window.ks",
                    window.as_bytes(),
                ),
                ("data/scenario/a.ks", ks.as_bytes()),
            ]),
        )
        .unwrap();
        let backup = temp_root("ptext-backup");
        let table = extract_tyrano(&root).unwrap();
        let key = table
            .strings
            .iter()
            .find(|s| s.source.starts_with("体力"))
            .unwrap()
            .key
            .clone();
        apply_tyrano(
            &root,
            &[(key, "Vitality \u{3000}\u{3000}\u{3000}/".to_string())],
            &backup,
        )
        .unwrap();
        let changed = read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks")
            .unwrap();
        let text = String::from_utf8(changed).unwrap();
        let line = text.lines().next().unwrap();
        assert!(line.contains("text=\"Vitality"), "{line}");
        assert!(!line.contains("size=\"36\""), "{line}");
        assert!(line.contains("size=\""), "{line}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn text_and_extra_entries_rewrite_archive_once() {
        let root = temp_root("combined");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        let original = build_asar(&[
            ("data/scenario/a.ks", "こんにちは。\n".as_bytes()),
            ("data/image/pic.bin", b"old-image"),
            ("data/image/keep.bin", b"keep"),
        ]);
        std::fs::write(&archive, &original).unwrap();
        let backup = temp_root("combined-backup");
        let table = extract_tyrano(&root).unwrap();
        let ks_key = table.strings[0].key.clone();
        let image_key = "resources/app.asar/data/image/pic.bin".to_string();
        let report = apply_tyrano_with_entries(
            &root,
            &[(ks_key, "Hello.".to_string())],
            &[(image_key, b"new-image".to_vec())],
            &[],
            true,
            false,
            &backup,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks")
                .unwrap(),
            b"Hello.\n"
        );
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/pic.bin")
                .unwrap(),
            b"new-image"
        );
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/keep.bin")
                .unwrap(),
            b"keep"
        );
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn batch_replaces_multiple_asar_entries_in_one_pass() {
        let root = temp_root("batch");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        std::fs::write(
            &archive,
            build_asar(&[
                ("data/image/a.bin", b"old-a"),
                ("data/image/b.bin", b"old-b"),
                ("data/image/keep.bin", b"keep"),
            ]),
        )
        .unwrap();
        replace_archive_entries_batch(
            &root,
            &[
                (
                    "resources/app.asar/data/image/a.bin".to_string(),
                    b"new-a-longer".to_vec(),
                ),
                (
                    "resources/app.asar/data/image/b.bin".to_string(),
                    b"new-b".to_vec(),
                ),
            ],
        )
        .unwrap();
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/a.bin")
                .unwrap(),
            b"new-a-longer"
        );
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/b.bin")
                .unwrap(),
            b"new-b"
        );
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/keep.bin")
                .unwrap(),
            b"keep"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
