#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-{name}-{}-{}",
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

    fn write_game_asar(root: &Path, files: &[(&str, &[u8])]) -> Vec<u8> {
        let archive = root.join("resources").join("app.asar");
        std::fs::create_dir_all(archive.parent().unwrap()).unwrap();
        let bytes = build_asar(files);
        std::fs::write(&archive, &bytes).unwrap();
        bytes
    }

    #[test]
    fn detects_and_extracts_asar_tyrano_script() {
        let root = temp_root("asar-extract");
        let ks = concat!(
            "; comment\n",
            "[chara_new name=\"hero\" jname=\"主人公\" storage=\"a.png\"]\n",
            "[glink text=\"プレイする\" target=\"*プレイ\"]\n",
            "[eval exp=\"f.label = '選択肢'\"]\n",
            "[tb_eval exp=\"f.item='栄養ドリンク'\" name=\"item\" cmd=\"=\" op=\"t\" val=\"栄養ドリンク\" val_2=\"undefined\"]\n",
            "[iscript]\n",
            "f.hello = \"テスト\";\n",
            "console.error(\"エラーは必須\");\n",
            "[endscript]\n",
            "#主人公\n",
            "こんにちは、[emb exp=\"f.name\"]さん。[r][p]\n",
        );
        write_game_asar(
            &root,
            &[
                ("package.json", br#"{"name":"tyranogame"}"#),
                ("tyrano/tyrano.js", b"// tyrano"),
                ("data/scenario/test.ks", ks.as_bytes()),
                ("data/bgimage/bg.png", b"not really an image"),
            ],
        );

        assert_eq!(crate::detect_engine(&root), crate::EngineId::TyranoScript);
        let table = extract_tyrano(&root).unwrap();
        assert_eq!(table.engine, "TyranoScript");
        let sources: Vec<&str> = table.strings.iter().map(|s| s.source.as_str()).collect();
        for expected in [
            "主人公",
            "プレイする",
            "選択肢",
            "栄養ドリンク",
            "テスト",
            "こんにちは、[emb exp=\"f.name\"]さん。[r][p]",
        ] {
            assert!(sources.contains(&expected), "missing {expected:?} in {sources:?}");
        }
        assert!(!sources.iter().any(|s| s.contains("エラーは必須")));
        let dialogue = table
            .strings
            .iter()
            .find(|s| s.source.starts_with("こんにちは"))
            .unwrap();
        assert!(dialogue.keep.iter().any(|k| k == "[emb exp=\"f.name\"]"));
        assert!(dialogue.keep.iter().any(|k| k == "[r]"));
        assert_eq!(dialogue.speaker.as_deref(), Some("主人公"));
        let assets = crate::images::scan_image_assets(&root);
        assert!(assets.iter().any(|a| a.rel_path == "resources/app.asar/data/bgimage/bg.png"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_and_extracts_loose_tyrano_script() {
        let root = temp_root("loose-extract");
        let scenario = root.join("data").join("scenario");
        std::fs::create_dir_all(&scenario).unwrap();
        std::fs::write(scenario.join("a.ks"), "テストです。\n[r]\n").unwrap();
        std::fs::create_dir_all(root.join("tyrano")).unwrap();
        assert_eq!(crate::detect_engine(&root), crate::EngineId::TyranoScript);
        let table = extract_tyrano(&root).unwrap();
        assert!(table.strings.iter().any(|s| s.source == "テストです。"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_asar_preserves_other_entries_and_undo_restores_exact_bytes() {
        let root = temp_root("asar-apply");
        let ks = "[glink text=\"プレイする\" target=\"*プレイ\"]\nこんにちは。[r]\n";
        let original = write_game_asar(
            &root,
            &[
                ("package.json", br#"{"name":"tyranogame"}"#),
                ("tyrano/tyrano.js", b"// tyrano"),
                ("data/scenario/test.ks", ks.as_bytes()),
                ("data/image/keep.bin", b"\x00\x01binary-keep\xff"),
            ],
        );
        let backup = temp_root("asar-backup");
        let table = extract_tyrano(&root).unwrap();
        let key_text = table
            .strings
            .iter()
            .find(|s| s.source == "プレイする")
            .unwrap()
            .key
            .clone();
        let key_line = table
            .strings
            .iter()
            .find(|s| s.source.starts_with("こんにちは"))
            .unwrap()
            .key
            .clone();
        let translations = vec![
            (key_text, "Play".to_string()),
            (key_line, "Hello.[r]".to_string()),
        ];
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 2);
        assert_eq!(report.files, 1);
        assert!(crate::apply::applied_files(&backup).iter().any(|f| f == "root:resources/app.asar"));
        let archive = root.join("resources").join("app.asar");
        let changed = read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/test.ks").unwrap();
        let changed_text = String::from_utf8(changed).unwrap();
        assert!(changed_text.contains("text=\"Play\""));
        assert!(changed_text.contains("Hello.[r]"));
        assert!(changed_text.contains("target=\"*プレイ\""));
        let keep = read_archive_entry_bytes(&root, "resources/app.asar/data/image/keep.bin").unwrap();
        assert_eq!(keep, b"\x00\x01binary-keep\xff");
        assert_ne!(std::fs::read(&archive).unwrap(), original);

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn asar_image_read_and_replace_preserve_scripts() {
        let root = temp_root("asar-image");
        write_game_asar(
            &root,
            &[
                ("data/scenario/a.ks", "[glink text=\"プレイする\"]\n".as_bytes()),
                ("data/bgimage/bg.png", b"\x89PNG\r\n\x1a\nold-image"),
            ],
        );
        let virtual_path = "resources/app.asar/data/bgimage/bg.png";
        let assets = crate::images::scan_image_assets(&root);
        assert!(assets.iter().any(|a| a.rel_path == virtual_path));
        let (raw, _, size) = crate::images::read_image_source(&root, virtual_path).unwrap();
        assert_eq!(raw, b"\x89PNG\r\n\x1a\nold-image");
        assert_eq!(size, raw.len() as u64);
        replace_archive_entry_bytes(&root, virtual_path, b"\x89PNG\r\n\x1a\nnew").unwrap();
        assert_eq!(
            read_archive_entry_bytes(&root, virtual_path).unwrap(),
            b"\x89PNG\r\n\x1a\nnew"
        );
        let ks = read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks").unwrap();
        assert!(String::from_utf8(ks).unwrap().contains("プレイする"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preserves_tyrano_layout_spaces() {
        let bgm = "BGM音量：\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}□□□\u{3000}\u{3000}OFF";
        let out = preserve_layout_spacing(bgm, "BGM Volume: □□□ OFF");
        assert_eq!(
            out,
            "BGM Volume:\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}□□□\u{3000}\u{3000}OFF"
        );
        let speed = "文字表示速度：\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}■□□\u{3000}\u{3000}速い";
        assert_eq!(
            preserve_layout_spacing(speed, "Text Speed: ■□□ Fast"),
            "Text Speed:\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}■□□\u{3000}\u{3000}Fast"
        );
        let sell = "1個売る\u{3000}\u{3000}\u{3000}\u{3000}300円";
        assert_eq!(
            preserve_layout_spacing(sell, "Sell one 300 yen"),
            "Sell one\u{3000}\u{3000}\u{3000}\u{3000}300 yen"
        );
        let item = "栄養ドリンク\u{3000}\u{3000}\u{3000}×";
        assert_eq!(
            preserve_layout_spacing(item, "Energy Drink ×"),
            "Energy Drink\u{3000}\u{3000}\u{3000}×"
        );
        let friendship = "『田中さん』\u{3000}\u{3000}☆☆☆☆\u{3000}\u{3000}関係性「フレ」\u{3000}\u{3000}\u{3000}\u{3000}友好度";
        let translated = preserve_layout_spacing(
            friendship,
            "Tanaka ☆☆☆☆ Relationship \"Friend\" Friendship",
        );
        assert!(translated.contains("Tanaka\u{3000}\u{3000}☆☆☆☆\u{3000}\u{3000}Relationship"));
        assert!(translated.contains("\u{3000}\u{3000}\u{3000}\u{3000}Friendship"));

        let (encoded, _runs) = encode_layout_spaces(bgm);
        assert!(encoded.contains("⟦MIMA_WS_0⟧"));
        assert!(encoded.contains("⟦MIMA_WS_1⟧"));
        // Model answered with plain spaces instead of markers: repair kicks in.
        assert_eq!(
            preserve_layout_spacing(bgm, "BGM Volume: □□□ OFF"),
            "BGM Volume:\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}□□□\u{3000}\u{3000}OFF"
        );

        // Spaces inside a KAG tag are syntax, not layout.
        let (tag_encoded, tag_runs) =
            encode_layout_spaces("[emb  exp=\"f.name\"]テストです。");
        assert!(tag_runs.is_empty());
        assert_eq!(tag_encoded, "[emb  exp=\"f.name\"]テストです。");

        // A layout run next to an inline tag must land outside the tag.
        let line = "……えっ？\u{3000}[emb exp=\"f.name_chara00_change\"]くん……？";
        assert_eq!(
            preserve_layout_spacing(line, "…eh? [emb exp=\"f.name_chara00_change\"]..."),
            "…eh?\u{3000}[emb exp=\"f.name_chara00_change\"]..."
        );
        // Already-corrupted cached translations get the tag restored exactly.
        assert_eq!(
            preserve_layout_spacing(
                line,
                "…eh?\u{3000}[emb\u{3000}exp=\"f.name_chara00_change\"]..."
            ),
            "…eh?\u{3000}[emb exp=\"f.name_chara00_change\"]..."
        );
        assert_eq!(
            preserve_layout_spacing(
                "[emb  exp=\"f.name\"]テストです。",
                "[emb\u{3000}exp=\"f.name\"]It is a test."
            ),
            "[emb  exp=\"f.name\"]It is a test."
        );
    }

    #[test]
    fn apply_repairs_tag_whitespace_and_keeps_call_prefix() {
        let root = temp_root("apply-tags");
        let ks = concat!(
            "[call target=\"*hp_chara00\"][emb exp=\"f.name_chara00\"]",
            "は70のダメージを受けた。[r][p]\n",
        );
        write_game_asar(&root, &[("data/scenario/001.ks", ks.as_bytes())]);
        let backup = temp_root("apply-tags-backup");
        let table = extract_tyrano(&root).unwrap();
        let key_line = table
            .strings
            .iter()
            .find(|s| s.source.starts_with("[emb exp=\"f.name_chara00\"]"))
            .unwrap()
            .key
            .clone();
        let corrupted =
            "[emb\u{3000}exp=\"f.name_chara00\"] took 70 damage.[r][p]";
        let report = apply_tyrano(
            &root,
            &[(key_line, corrupted.to_string())],
            &backup,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        let changed = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/001.ks",
        )
        .unwrap();
        let changed_text = String::from_utf8(changed).unwrap();
        assert_eq!(
            changed_text,
            "[call target=\"*hp_chara00\"][emb exp=\"f.name_chara00\"] took 70 damage.[r][p]\n"
        );
        assert!(!changed_text.contains('\u{3000}'));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn apply_sanitizes_brackets_in_tag_values() {
        let root = temp_root("apply-brackets");
        let ks = concat!(
            "[glink text=\"プレイする\" target=\"*プレイ\"]\n",
            "[eval exp=\"f.name = '主人公'\"]\n",
        );
        write_game_asar(&root, &[("data/scenario/a.ks", ks.as_bytes())]);
        let backup = temp_root("apply-brackets-backup");
        let table = extract_tyrano(&root).unwrap();
        let key_attr = table
            .strings
            .iter()
            .find(|s| s.source == "プレイする")
            .unwrap()
            .key
            .clone();
        let key_expr = table
            .strings
            .iter()
            .find(|s| s.source == "主人公")
            .unwrap()
            .key
            .clone();
        apply_tyrano(
            &root,
            &[
                (key_attr, "Play [NEW]".to_string()),
                (key_expr, "Hero [x]".to_string()),
            ],
            &backup,
        )
        .unwrap();
        let changed = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/a.ks",
        )
        .unwrap();
        let changed_text = String::from_utf8(changed).unwrap();
        assert!(changed_text.contains("text=\"Play ［NEW］\""), "{changed_text}");
        assert!(
            changed_text.contains("f.name = 'Hero ［x］'"),
            "{changed_text}"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn apply_loose_tyrano_roundtrip() {
        let root = temp_root("loose-apply");
        let scenario = root.join("data").join("scenario");
        std::fs::create_dir_all(&scenario).unwrap();
        let file = scenario.join("a.ks");
        let original = "テストです。\n";
        std::fs::write(&file, original).unwrap();
        std::fs::create_dir_all(root.join("tyrano")).unwrap();
        let backup = temp_root("loose-backup");
        let table = extract_tyrano(&root).unwrap();
        let key = table.strings[0].key.clone();
        let report = apply_tyrano(&root, &[(key, "It is a test.".into())], &backup).unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "It is a test.\n");
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
