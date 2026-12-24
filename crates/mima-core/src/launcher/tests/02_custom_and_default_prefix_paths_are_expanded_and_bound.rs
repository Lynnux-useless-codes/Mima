    #[test]
    fn custom_and_default_prefix_paths_are_expanded_and_bound() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("prefix-plan");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let prefix_dir = dir.join("custom-prefix");
        std::fs::create_dir_all(&prefix_dir).unwrap();

        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe.clone(),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: Some("~/Games/Prefix/Mima/my-game".into()),
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        let home = home_dir().unwrap();
        let expected_home_prefix = home.join("Games/Prefix/Mima/my-game");
        assert_eq!(env["WINEPREFIX"], expected_home_prefix.to_string_lossy());
        if expected_home_prefix.exists() {
            let joined = plan.args.join(" ");
            assert!(joined.contains(&format!(
                "--bind {} {}",
                expected_home_prefix.display(),
                expected_home_prefix.display()
            )));
        }

        let mut req2 = req;
        req2.prefix = Some(prefix_dir.to_string_lossy().into_owned());
        let plan = build_launch_plan(&req2).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert_eq!(env["WINEPREFIX"], prefix_dir.to_string_lossy());
        let joined = plan.args.join(" ");
        let pstr = prefix_dir.to_string_lossy();
        assert!(joined.contains(&format!("--bind {pstr} {pstr}")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_prefix_id_prefers_known_ids_and_sanitizes_names() {
        let dir = temp_dir("prefix-id");
        assert_eq!(
            game_prefix_id(&dir, "My Cool Game!", None),
            "my_cool_game"
        );
        assert_eq!(
            game_prefix_id(&dir, "Fancy Game", Some("m123abc")),
            "m123abc"
        );
        assert_eq!(
            game_prefix_id(&dir, "RJ01452935 Something", None),
            "rj01452935"
        );
        std::fs::write(dir.join("steam_appid.txt"), "123456\n").unwrap();
        assert_eq!(
            game_prefix_id(&dir, "Steam Game", Some("m123")),
            "steam-123456"
        );
        let nested = dir.join("XLibrary/My Game/v1");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            game_prefix_id(&nested, "My Game", None),
            "my_game"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patches_nwjs_chromium_args_like_env_sh() {
        let raw = r#" --disable-features=Foo --some-flag"#;
        let patched = patch_chromium_args_string(raw, "Normal Game", false);
        assert!(patched.contains("--use-gl=angle"));
        assert!(patched.contains("--use-angle=swiftshader"));
        assert!(patched.contains("--disable-accelerated-video-decode"));
        assert!(patched.contains("--disable-features=AudioDuckingWin,Foo,GlobalMediaControls,InternalMediaSession,MediaSessionService,SystemMediaControls,WebAppSystemMediaControls"));
        assert!(!patched.contains("--in-process-gpu"));

        let old = patch_chromium_args_string(" --use-angle=swiftshader --use-gl=angle --in-process-gpu", "Old", true);
        assert!(!old.contains("--use-angle=swiftshader"));
        assert!(!old.contains("--use-gl=angle"));
        assert!(!old.contains("--in-process-gpu"));
        assert!(old.contains("--disable-accelerated-video-decode"));

        let legend = patch_chromium_args_string(" --use-angle=swiftshader --in-process-gpu", "エロ娘LEGEND", false);
        assert!(legend.contains("--in-process-gpu"));
        assert!(legend.contains("--use-angle=swiftshader"));

        // File-level patch only runs when package.json and nw.dll both exist.
        let dir = temp_dir("nwjs");
        std::fs::write(
            dir.join("package.json"),
            "{\n  \"window\": {\"title\": \"Test\"},\n  \"chromium-args\": \" --a --disable-features=X\"\n}\n",
        )
        .unwrap();
        assert!(!patch_nwjs_chromium_args(&dir).unwrap());
        std::fs::write(dir.join("nw.dll"), b"dll").unwrap();
        assert!(patch_nwjs_chromium_args(&dir).unwrap());
        let text = std::fs::read_to_string(dir.join("package.json")).unwrap();
        assert!(text.contains("--use-gl=angle"));
        assert!(text.contains("AudioDuckingWin"));
        assert!(text.contains("--disable-features="));
        assert!(text.contains("\"chromium-args\": \" --a"));
        // Running again is idempotent.
        assert!(!patch_nwjs_chromium_args(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn process_tree_snapshots_and_signals_children() {
        #[cfg(target_os = "linux")]
        {
            if !Path::new("/bin/sh").is_file() {
                return;
            }
            let mut child = Command::new("/bin/sh")
                .args(["-c", "sleep 30 & wait"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let root = child.id();
            let mut tree = Vec::new();
            for _ in 0..40 {
                tree = process_tree(root);
                if tree.len() >= 2 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            assert!(tree.len() >= 2, "expected shell + sleep in {tree:?}");
            assert!(tree.iter().any(|t| t.pid == root));
            assert!(tree.iter().any(|t| t.pid != root));
            // Children are listed before the root so graceful signals can be
            // delivered before the launcher exits.
            assert_eq!(tree.last().map(|t| t.pid), Some(root));
            signal_process_tree(&tree, libc::SIGTERM);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut status = None;
            while std::time::Instant::now() < deadline {
                if let Some(st) = child.try_wait().unwrap() {
                    status = Some(st);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if status.is_none() {
                signal_process_tree(&tree, libc::SIGKILL);
                unsafe {
                    libc::kill(root as i32, libc::SIGKILL);
                }
                let _ = child.wait();
                panic!("process tree did not exit after SIGTERM");
            }
        }
    }
