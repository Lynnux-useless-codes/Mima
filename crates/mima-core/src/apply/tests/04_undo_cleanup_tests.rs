    #[cfg(unix)]
    #[test]
    fn undo_clears_manifest_even_when_backup_folder_cleanup_fails() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_dir("cleanup-root");
        let data = root.join("data");
        let backup = temp_dir("cleanup-backup");
        write(
            &data.join("System.json"),
            &serde_json::json!({"gameTitle": "Original"}),
        );
        let pairs = vec![(
            "System.json#gameTitle".to_string(),
            "Translated".to_string(),
        )];
        apply_rpgm(&root, &pairs, &backup).unwrap();
        assert!(is_applied(&backup));

        // A read-only extra folder makes remove_dir_all fail the way an open
        // hard-linked backup does on FUSE (ENOTEMPTY/EACCES).
        let locked = backup.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("keep"), b"x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();

        let report = undo_rpgm(&root, &backup).unwrap();
        assert_eq!(report.files, 1);
        assert!(!is_applied(&backup));
        let system: Value = serde_json::from_str(
            &std::fs::read_to_string(data.join("System.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(system["gameTitle"], "Original");

        let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
