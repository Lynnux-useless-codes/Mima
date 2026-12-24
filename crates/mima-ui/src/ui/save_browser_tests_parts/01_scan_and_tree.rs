    #[test]
    fn scans_json_and_sav_saves_recursively_and_skips_other_files() {
        let dir = temp_dir("save-scan");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("savedata1.json"), "{}").unwrap();
        std::fs::write(dir.join("sub").join("savedata2.JSON"), "{}").unwrap();
        std::fs::write(dir.join("BrothelLevel_AutoSave_1.sav"), "{}").unwrap();
        std::fs::write(dir.join("sub").join("Slot_3.SAV"), "{}").unwrap();
        std::fs::write(dir.join("data999.ksd"), "{}").unwrap();
        std::fs::write(dir.join("sub").join("DATA0.KDT"), "{}").unwrap();
        std::fs::write(dir.join("file1.rpgsave"), "{}").unwrap();
        std::fs::write(dir.join("sub").join("GLOBAL.RPGSAVE"), "{}").unwrap();
        std::fs::write(dir.join("1-1-LT1.save"), "{}").unwrap();
        std::fs::write(dir.join("sub").join("AUTO-1.SAVE"), "{}").unwrap();
        std::fs::write(dir.join("persistent"), "{}").unwrap();
        std::fs::write(dir.join("file1.rpgsave.bak"), "{}").unwrap();
        std::fs::write(dir.join("savedata1.json.bak"), "{}").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a save").unwrap();
        std::fs::write(dir.join(".hidden.json"), "{}").unwrap();
        let files = scan_save_folder(&dir).unwrap();
        let mut names: Vec<_> = files.iter().map(|f| f.rel_path.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "1-1-LT1.save",
                "BrothelLevel_AutoSave_1.sav",
                "data999.ksd",
                "file1.rpgsave",
                "persistent",
                "savedata1.json",
                "sub/AUTO-1.SAVE",
                "sub/DATA0.KDT",
                "sub/GLOBAL.RPGSAVE",
                "sub/Slot_3.SAV",
                "sub/savedata2.JSON",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_openbor_save_files_and_ignores_unrelated_cfg() {
        let dir = temp_dir("openbor-scan");
        std::fs::write(dir.join("Femtazio.s00"), "void main() {}\n").unwrap();
        std::fs::write(dir.join("Femtazio.s07"), "void main() {}\n").unwrap();
        let mut hi = vec![0u8; 544];
        hi[0..4].copy_from_slice(&0x0003_3747u32.to_le_bytes());
        std::fs::write(dir.join("Femtazio.hi"), &hi).unwrap();
        let mut cfg = vec![0u8; 324];
        cfg[0..4].copy_from_slice(&0x0003_3748u32.to_le_bytes());
        std::fs::write(dir.join("Femtazio.cfg"), &cfg).unwrap();
        std::fs::write(dir.join("other.cfg"), b"not openbor").unwrap();
        let files = scan_save_folder(&dir).unwrap();
        let mut names: Vec<_> = files.iter().map(|f| f.rel_path.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            vec!["Femtazio.cfg", "Femtazio.hi", "Femtazio.s00", "Femtazio.s07"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_and_labels_nrbf_and_es3_files() {
        let dir = temp_dir("nrbf-scan");
        let mut nrbf = vec![0u8; 32];
        nrbf[..17].copy_from_slice(&[
            0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 1, 0, 0, 0, 0, 0, 0, 0,
        ]);
        std::fs::write(dir.join("Auto_0.sav"), &nrbf).unwrap();
        std::fs::write(dir.join("plain.sav"), "{}").unwrap();
        std::fs::write(dir.join("SaveFile.es3"), b"{}").unwrap();
        std::fs::create_dir_all(dir.join("Save")).unwrap();
        std::fs::write(
            dir.join("Save").join("Save1.txt"),
            br#"{"gold":{"__type":"System.Int32,mscorlib","value":5}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("Save").join("notes.txt"), "not a save").unwrap();
        let files = scan_save_folder(&dir).unwrap();
        let labels: std::collections::BTreeMap<_, _> = files
            .iter()
            .map(|f| (f.rel_path.clone(), f.format_label))
            .collect();
        assert_eq!(labels["Auto_0.sav"], ".NET BinaryFormatter save");
        assert_eq!(labels["plain.sav"], "SAV save");
        assert_eq!(labels["SaveFile.es3"], "Easy Save 3 save");
        assert_eq!(labels["Save/Save1.txt"], "Easy Save 3 save");
        assert!(!labels.contains_key("Save/notes.txt"));
        assert_eq!(
            save_file_format_label(&dir.join("Auto_0.sav").to_string_lossy()),
            ".NET BinaryFormatter save"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_path_input_accepts_files_dirs_quotes_and_rejects_missing() {
        let dir = temp_dir("save-path");
        let file = dir.join("save.json");
        std::fs::write(&file, "{}").unwrap();
        let dir_str = dir.to_string_lossy().into_owned();
        let file_str = file.to_string_lossy().into_owned();
        assert_eq!(resolve_save_path_input(&dir_str).unwrap(), dir);
        assert_eq!(resolve_save_path_input(&file_str).unwrap(), file);
        assert_eq!(
            resolve_save_path_input(&format!("  \"{file_str}\"  ")).unwrap(),
            file
        );
        assert_eq!(
            resolve_save_path_input(&format!("'{dir_str}'")).unwrap(),
            dir
        );
        assert!(resolve_save_path_input("   ").is_err());
        assert!(resolve_save_path_input(&format!("{dir_str}/missing.json")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_edit_insert_handles_filters_selection_and_undo() {
        // Plain insertion at caret.
        let mut text = "12".to_string();
        let mut edit = LineEditState::default();
        edit.cursor = 1;
        assert!(line_edit_insert(&mut text, &mut edit, "3", LineEditMode::Int));
        assert_eq!(text, "132");
        assert_eq!(edit.cursor, 2);

        // Int allows a leading minus only at the start.
        let mut text = "12".to_string();
        let mut edit = LineEditState::default();
        edit.cursor = 0;
        assert!(line_edit_insert(&mut text, &mut edit, "-", LineEditMode::Int));
        assert_eq!(text, "-12");
        edit.cursor = 1;
        assert!(!line_edit_insert(&mut text, &mut edit, "-", LineEditMode::Int));
        assert_eq!(text, "-12");

        // Float allows signs after exponent.
        let mut text = "1".to_string();
        let mut edit = LineEditState::at_end(&text);
        assert!(line_edit_insert(&mut text, &mut edit, "e-2", LineEditMode::Float));
        assert_eq!(text, "1e-2");

        // Single-line strings drop control characters.
        let mut text = String::new();
        let mut edit = LineEditState::default();
        assert!(line_edit_insert(
            &mut text,
            &mut edit,
            "a\nb\tc\r",
            LineEditMode::Str
        ));
        assert_eq!(text, "abc");

        // Selection replacement has a single undo step.
        let mut text = "12345".to_string();
        let mut edit = LineEditState::default();
        edit.anchor = Some(1);
        edit.cursor = 4;
        assert!(line_edit_insert(&mut text, &mut edit, "9", LineEditMode::Int));
        assert_eq!(text, "195");
        assert_eq!(edit.cursor, 2);
        assert_eq!(edit.anchor, None);
        assert_eq!(edit.undo.pop(), Some(("12345".to_string(), 4)));

        // Replacing a selection with identical text still collapses it.
        let mut text = "abc".to_string();
        let mut edit = LineEditState::default();
        edit.anchor = Some(0);
        edit.cursor = 3;
        assert!(!line_edit_insert(&mut text, &mut edit, "abc", LineEditMode::Str));
        assert_eq!(text, "abc");
        assert_eq!(edit.anchor, None);
        assert_eq!(edit.cursor, 3);
    }

    #[test]
    fn build_save_tree_groups_files_into_directories() {
        let entries = vec![
            SaveFileEntry {
                path: "/tmp/Runtime/missions.json".into(),
                file_name: "missions.json".into(),
                rel_path: "missions.json".into(),
                size: 10,
                modified: None,
                format_label: "JSON save",
            },
            SaveFileEntry {
                path: "/tmp/Runtime/PersonalDiary/diary.json".into(),
                file_name: "diary.json".into(),
                rel_path: "PersonalDiary/diary.json".into(),
                size: 10,
                modified: None,
                format_label: "JSON save",
            },
            SaveFileEntry {
                path: "/tmp/Runtime/a/b/deep.sav".into(),
                file_name: "deep.sav".into(),
                rel_path: "a/b/deep.sav".into(),
                size: 10,
                modified: None,
                format_label: "SAV save",
            },
        ];
        let tree = build_save_tree(&entries);
        assert_eq!(tree.file_count(), 3);
        assert_eq!(tree.files.len(), 1);
        assert_eq!(tree.files[0].file_name, "missions.json");
        let diary = tree.dirs.get("PersonalDiary").unwrap();
        assert_eq!(diary.files[0].file_name, "diary.json");
        let deep = tree.dirs.get("a").unwrap().dirs.get("b").unwrap();
        assert_eq!(deep.files[0].file_name, "deep.sav");
    }

    #[test]
    fn cheat_game_name_uses_parent_for_www_and_game_folders() {
        let dir = temp_dir("cheat-name");
        let game = dir.join("My Game");
        std::fs::create_dir_all(game.join("www")).unwrap();
        std::fs::create_dir_all(game.join("Game")).unwrap();
        assert_eq!(cheat_game_name(&game), "My Game");
        assert_eq!(cheat_game_name(&game.join("www")), "My Game");
        assert_eq!(cheat_game_name(&game.join("Game")), "My Game");
        let _ = std::fs::remove_dir_all(&dir);
    }

