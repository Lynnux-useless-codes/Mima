#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-demo-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn demo_session_is_temporary_and_removed() {
        let base = temp_dir("session-base");
        let root = create_demo_session_in(&base.join("demo-sessions")).unwrap();
        let session = root.parent().unwrap().to_path_buf();
        assert!(session
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(DEMO_DIR_PREFIX));
        assert!(root.join("www/data/System.json").is_file());
        let project_path = root.join("www").to_string_lossy().into_owned();
        assert!(is_demo_artifact_path(&project_path));
        let (found_session, pid) = demo_session_info(&project_path).unwrap();
        assert_eq!(found_session, session);
        assert_eq!(pid, std::process::id());
        remove_demo_session(&root);
        assert!(!session.exists());
        assert!(!base.join("demo-sessions").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cleanup_removes_only_dead_demo_sessions() {
        let base = temp_dir("cleanup");
        let dead = base.join("mima-demo-4294967295-1");
        std::fs::create_dir_all(&dead).unwrap();
        let live_pid = std::process::id();
        let live = base.join(format!("mima-demo-{live_pid}-2"));
        std::fs::create_dir_all(&live).unwrap();
        let unrelated = base.join("keep-me");
        std::fs::create_dir_all(&unrelated).unwrap();
        clean_session_entries(&base, live_pid);
        assert!(!dead.exists());
        assert!(live.exists());
        assert!(unrelated.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn demo_game_extracts_and_roundtrips_apply_undo() {
        let dir = temp_dir("extract");
        write_demo_game(&dir).unwrap();
        let root = dir.join("www");
        assert!(root.join("data/System.json").is_file());
        assert!(root.join("js/rpg_core.js").is_file());
        assert_eq!(crate::detect_engine(&root), crate::EngineId::RpgMakerMv);

        let table = crate::extract_rpgm(&root).unwrap();
        assert!(
            table.strings.len() > 60,
            "demo should have plenty of strings, got {}",
            table.strings.len()
        );
        let keys: Vec<&str> = table.strings.iter().map(|s| s.key.as_str()).collect();
        assert!(keys.contains(&"System.json#gameTitle"));
        assert!(keys.contains(&"Map001.json#e1/p0/i1"));
        assert!(keys.contains(&"Map002.json#e1/p0/c7"));
        assert!(keys.contains(&"CommonEvents.json#1/c3"));
        assert!(keys.contains(&"Actors.json#1/name"));
        assert!(keys.contains(&"js/plugins.js#p0/WindowTitle"));
        assert!(keys.iter().any(|k| k.starts_with("bookshelf/")));

        let image = std::fs::read(root.join("img/pictures/demo_menu.png")).unwrap();
        assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(crate::images::scan_image_assets(&root)
            .iter()
            .any(|a| a.rel_path == "img/pictures/demo_menu.png"));

        let backup = dir.join("backup");
        let before = std::fs::read(root.join("data/Map001.json")).unwrap();
        crate::apply_rpgm(
            &root,
            &[
                ("Map001.json#displayName".into(), "Demo Village".into()),
                (
                    "Map001.json#e1/p0/i1".into(),
                    "Oh, traveler! Welcome.".into(),
                ),
            ],
            &backup,
        )
        .unwrap();
        let after: Value =
            serde_json::from_slice(&std::fs::read(root.join("data/Map001.json")).unwrap())
                .unwrap();
        assert_eq!(after["displayName"], "Demo Village");
        crate::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(
            std::fs::read(root.join("data/Map001.json")).unwrap(),
            before
        );

        let marker = root.join("data/Actors.json");
        let modified = b"{\"kept\":true}".to_vec();
        std::fs::write(&marker, &modified).unwrap();
        write_demo_game(&dir).unwrap();
        assert_eq!(std::fs::read(&marker).unwrap(), modified);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
