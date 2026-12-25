#[cfg(test)]
mod button_fit_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-button-fit-{name}-{}-{}",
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
        concat!(
            "[eval exp=\"f.select_friend = '『田中さん』　　☆☆☆☆　　関係性「フレ」　友好度' + f.count_love\" cond=\"\"]\n",
            "[glink color=\"btn_00_blue_left\" size=\"36\" x=\"40\" y=\"260\" width=\"500\" text=\"&f.select_friend\" target=\"*x\"]\n",
            "[glink color=\"btn_00_blue_left\" size=\"36\" x=\"40\" y=\"360\" width=\"260\" text=\"短い\" target=\"*y\"]\n",
            "[glink color=\"btn_00_blue_left\" size=\"36\" x=\"40\" y=\"460\" width=\"900\" text=\"短い\" target=\"*z\"]\n",
        )
    }

    fn write_fixture(root: &Path) -> Vec<u8> {
        let bytes = build_asar(&[
            (
                "data/system/Config.tjs",
                b";defaultFontSize=32\n;userFace=MissingFont\n",
            ),
            ("data/scenario/first.ks", scenario().as_bytes()),
        ]);
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.asar"), &bytes).unwrap();
        bytes
    }

    fn translations(root: &Path) -> Vec<(String, String)> {
        let table = extract_tyrano(root).unwrap();
        let find = |line: &str| {
            table
                .strings
                .iter()
                .find(|s| s.key.contains(line))
                .unwrap_or_else(|| panic!("missing translation for {line}"))
                .key
                .clone()
        };
        vec![
            (
                find("#L0:expr:0:0"),
                "『Ms. Tanaka』　　☆☆☆☆　　Relationship: \"Friends\"　　Affinity"
                    .to_string(),
            ),
            (find("#L2:text:0"), "A very long button label".to_string()),
            (find("#L3:text:0"), "Short".to_string()),
        ]
    }

    fn size_of(line: &str) -> i32 {
        let args = crate::kirikiri::parse_tag_attrs(line);
        args.iter()
            .find(|a| a.name == "size")
            .and_then(|a| a.value.parse::<i32>().ok())
            .unwrap_or(0)
    }

    #[test]
    fn shrinks_static_and_variable_glink_labels_to_one_line() {
        let root = temp_root("asar");
        let backup = temp_root("asar-backup");
        let original = write_fixture(&root);
        let translations = translations(&root);
        apply_tyrano(&root, &translations, &backup).unwrap();
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].contains("Relationship: \u{201D}Friends\u{201D}"), "{}", lines[0]);
        assert!(lines[1].contains("text=\"&f.select_friend\""), "{}", lines[1]);
        assert!(size_of(lines[1]) < 36, "{}", lines[1]);
        assert!(size_of(lines[1]) >= 10, "{}", lines[1]);
        assert!(lines[2].contains("text=\"A very long button label\""), "{}", lines[2]);
        assert!(size_of(lines[2]) < 36, "{}", lines[2]);
        // Wide button still fits at the original font size.
        assert_eq!(size_of(lines[3]), 36, "{}", lines[3]);

        let after = std::fs::read(root.join("resources/app.asar")).unwrap();
        let again = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), after);

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
