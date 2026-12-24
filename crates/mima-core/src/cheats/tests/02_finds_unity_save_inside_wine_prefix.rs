    #[test]
    fn finds_unity_save_inside_wine_prefix() {
        let dir = temp_dir("prefix-save");
        let game = dir.join("Project Exhibitionist/v3.0.1 Steam");
        std::fs::create_dir_all(game.join("Project Exhibitionist_Data")).unwrap();
        std::fs::write(
            game.join("Project Exhibitionist_Data/app.info"),
            "JoystickyLabs\nProject Exhibitionist",
        )
        .unwrap();
        std::fs::write(game.join("Project Exhibitionist.exe"), b"MZ").unwrap();

        let prefix = dir.join("prefix");
        let app = prefix.join(
            "drive_c/users/steamuser/AppData/LocalLow/JoystickyLabs/Project Exhibitionist",
        );
        let runtime = app.join("ProjectExhibitionist/GameData/Runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("missions.json"), "{\"missions\":[]}").unwrap();
        std::fs::write(runtime.join("progression.json"), "{\"level\":3}").unwrap();
        std::fs::write(runtime.join("story_progress.json"), "{\"version\":1}").unwrap();
        std::fs::create_dir_all(app.join("SteamCloud/76561197960287930")).unwrap();
        std::fs::write(
            app.join("SteamCloud/76561197960287930/state.json"),
            "{\"format\":1}",
        )
        .unwrap();
        std::fs::create_dir_all(app.join("CielOS_State")).unwrap();
        std::fs::write(
            app.join("CielOS_State/phone-media-sync.json"),
            "{\"photos\":[]}",
        )
        .unwrap();
        // An unrelated company/game in the same prefix must not be chosen.
        let other = prefix.join(
            "drive_c/users/steamuser/AppData/LocalLow/OtherStudio/OtherGame",
        );
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("save.json"), "{}").unwrap();

        // The game folder itself has no save; the prefix scan finds the
        // ProjectExhibitionist runtime progression save.
        assert!(find_game_save_file(&game).is_none());
        assert_eq!(
            find_game_save_file_in_prefix(&game, &prefix),
            Some(runtime.join("progression.json"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_engines_have_no_cheat_catalog() {
        let root = temp_dir("unsupported");
        assert!(available_cheats(&root, EngineId::Unsupported).is_empty());
        assert!(available_cheats(&root, EngineId::Kirikiri).is_empty());
        assert!(install_cheat(&root, EngineId::Unsupported, "anything").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_save_files_in_common_game_folders() {
        let root = temp_dir("find-save");
        make_rpgm_mv(&root);
        std::fs::create_dir_all(root.join("www/save")).unwrap();
        let save = root.join("www/save/file1.rpgsave");
        std::fs::write(&save, "{}").unwrap();
        assert_eq!(find_game_save_file(&root), Some(save.clone()));

        let renpy = temp_dir("find-renpy");
        std::fs::create_dir_all(renpy.join("game/saves")).unwrap();
        let save2 = renpy.join("game/saves/1-1-LT1.save");
        std::fs::write(&save2, "not-real").unwrap();
        assert_eq!(find_game_save_file(&renpy), Some(save2));

        let es3 = temp_dir("find-es3");
        std::fs::create_dir_all(es3.join("Save")).unwrap();
        let save3 = es3.join("Save/Save1.txt");
        std::fs::write(
            &save3,
            r#"{"gold":{"__type":"System.Int32,mscorlib","value":5}}"#,
        )
        .unwrap();
        assert_eq!(find_game_save_file(&es3), Some(save3));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&renpy);
        let _ = std::fs::remove_dir_all(&es3);
    }
