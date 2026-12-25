fn tyrano_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mima-cheats-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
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
fn tyrano_cheat_panel_installs_and_uninstalls_cleanly() {
    let root = tyrano_temp_dir("tyrano");
    let dir = root.join("resources");
    std::fs::create_dir_all(&dir).unwrap();
    let index = format!(
        "<html><head><!-- {} --></head><body><script src=\"./tyrano/tyrano.js\"></script></body></html>",
        "comment padding ".repeat(12)
    );
    let index_bytes = index.as_bytes();
    let original = build_asar(&[
        ("index.html", index_bytes),
        ("tyrano/tyrano.js", b"// tyrano engine"),
        ("data/scenario/first.ks", b"Hello\n"),
    ]);
    std::fs::write(dir.join("app.asar"), &original).unwrap();
    assert_eq!(detect_engine(&root), EngineId::TyranoScript);

    let list = available_cheats(&root, EngineId::TyranoScript);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "tyrano_cheat_ui");
    assert!(!list[0].installed);

    install_cheat(&root, EngineId::TyranoScript, "tyrano_cheat_ui").unwrap();
    let changed =
        crate::tyrano::read_archive_entry_bytes(&root, "resources/app.asar/index.html")
            .unwrap();
    assert_eq!(changed.len(), index_bytes.len());
    let text = String::from_utf8(changed).unwrap();
    assert!(text.contains("<!--mima-tyrano-cheats-->"));
    assert!(text.contains("../mima_tyrano_cheats.js"));
    assert!(text.contains("./tyrano/tyrano.js"));
    let script =
        std::fs::read_to_string(root.join("resources/mima_tyrano_cheats.js")).unwrap();
    assert!(script.starts_with("/* Mima TyranoScript Cheat Panel */"));
    assert!(script.contains("Filter key or value"));
    assert!(script.contains("Apply all visible variable edits"));
    assert_eq!(
        crate::tyrano::read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks"
        )
        .unwrap(),
        b"Hello\n"
    );

    // Re-installing must not duplicate the injected block.
    install_cheat(&root, EngineId::TyranoScript, "tyrano_cheat_ui").unwrap();
    let again =
        crate::tyrano::read_archive_entry_bytes(&root, "resources/app.asar/index.html")
            .unwrap();
    let again_text = String::from_utf8(again).unwrap();
    assert_eq!(again_text.matches("mima-tyrano-cheats").count(), 1);

    uninstall_cheat(&root, EngineId::TyranoScript, "tyrano_cheat_ui").unwrap();
    assert_eq!(
        crate::tyrano::read_archive_entry_bytes(&root, "resources/app.asar/index.html")
            .unwrap(),
        index_bytes
    );
    assert!(!root.join("resources/mima_tyrano_cheats.js").exists());
    assert_eq!(
        crate::tyrano::read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks"
        )
        .unwrap(),
        b"Hello\n"
    );
    // The fast in-place path keeps the whole archive byte-identical.
    assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
    assert!(!root.join(".mima/cheats/manifest.json").exists());
    assert!(!available_cheats(&root, EngineId::TyranoScript)[0].installed);
    let _ = std::fs::remove_dir_all(&root);
}
