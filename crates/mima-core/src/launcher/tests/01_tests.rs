    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-launcher-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_exec(path: &Path, data: &str) {
        std::fs::write(path, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// Install fake tool paths for this test thread so launch-plan tests do
    /// not require host-installed bubblewrap/umu-run/python3.
    struct FakeTools {
        dir: PathBuf,
    }

    impl Drop for FakeTools {
        fn drop(&mut self) {
            TEST_TOOL_OVERRIDES.with(|m| m.borrow_mut().clear());
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fake_tools(names: &[&str]) -> FakeTools {
        let dir = temp_dir("fake-tools");
        let mut map = std::collections::HashMap::new();
        for name in names {
            let path = dir.join(name);
            write_exec(&path, "#!/bin/sh\nexit 0\n");
            map.insert((*name).to_string(), path.to_string_lossy().into_owned());
        }
        TEST_TOOL_OVERRIDES.with(|m| *m.borrow_mut() = map);
        FakeTools { dir }
    }

    #[test]
    fn finds_and_sorts_game_executables() {
        let dir = temp_dir("find");
        std::fs::write(dir.join("Game.exe"), b"exe").unwrap();
        std::fs::write(dir.join("HelperTool.exe"), b"exe").unwrap();
        std::fs::write(dir.join("unins000.exe"), b"exe").unwrap();
        std::fs::write(dir.join("UnityCrashHandler64.exe"), b"exe").unwrap();
        std::fs::write(dir.join("launch.sh"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("game.py"), "print(1)\n").unwrap();
        std::fs::write(dir.join("readme.txt"), "no").unwrap();
        let found = find_executables(&dir);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.first().map(String::as_str), Some("Game.exe"));
        assert!(names.contains(&"HelperTool.exe".to_string()));
        assert!(names.contains(&"launch.sh".to_string()));
        assert!(names.contains(&"game.py".to_string()));
        assert!(!names.contains(&"unins000.exe".to_string()));
        assert!(!names.contains(&"UnityCrashHandler64.exe".to_string()));
        assert!(!names.contains(&"readme.txt".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_exe_plan_with_bwrap_umu_locale_and_network_toggle() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("exe-plan");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe.clone(),
            args: vec!["--extra".into()],
            locale: Some("ja_JP.UTF-8".into()),
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        assert!(plan.program.ends_with("bwrap"), "{}", plan.program);
        let args = plan.args.join(" ");
        for needle in [
            "--die-with-parent",
            "--unshare-pid",
            "--new-session",
            "--ro-bind / /",
            "--dev-bind /dev /dev",
            "--proc /proc",
            "--tmpfs /tmp",
            "--unshare-net",
            "umu-run",
            &exe.to_string_lossy(),
            "--extra",
        ] {
            assert!(args.contains(needle), "missing {needle:?} in {args}");
        }
        assert_eq!(plan.cwd, dir.canonicalize().unwrap());
        assert_eq!(plan.log_file.file_name().unwrap(), "latest.log");
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert_eq!(env["LANG"], "ja_JP.UTF-8");
        assert_eq!(env["LC_ALL"], "ja_JP.UTF-8");
        assert_eq!(env["UNITY_DISABLE_DXVA"], "1");
        assert_eq!(env["GAMEID"], "umu-unity-shared");
        assert!(env["WINEPREFIX"].ends_with("Games/Prefix/Mima/default"));
        assert!(env["PROTONPATH"].ends_with("GE-Proton11-1"));
        assert_eq!(env["TMPDIR"], "/tmp");
        assert_eq!(env["TMP"], "/tmp");
        assert_eq!(env["TEMP"], "/tmp");
        assert_eq!(env["TEMPDIR"], "/tmp");

        let mut online = req.clone();
        online.online = true;
        online.locale = None;
        let plan = build_launch_plan(&online).unwrap();
        assert!(!plan.args.iter().any(|a| a == "--unshare-net"));
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        assert!(!env.contains_key("LANG"));

        let mut raw = req;
        raw.raw = true;
        let plan = build_launch_plan(&raw).unwrap();
        assert!(plan.program.ends_with("umu-run"), "{}", plan.program);
        assert_eq!(plan.args[0], exe.canonicalize().unwrap().to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_env_exposes_system_audio_libraries_for_direct_games() {
        if !Path::new("/run/current-system/sw/lib").is_dir() {
            return;
        }
        let _tools = fake_tools(&["bwrap"]);
        let dir = temp_dir("audio-env");
        let sh = dir.join("Launch.sh");
        write_exec(&sh, "#!/bin/sh\nexit 0\n");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: sh,
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let plan = build_launch_plan(&req).unwrap();
        let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
        let ld = env
            .get("LD_LIBRARY_PATH")
            .expect("LD_LIBRARY_PATH set for direct launches");
        assert!(
            ld.split(':').any(|p| p == "/run/current-system/sw/lib"),
            "missing system lib dir in {ld}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_shell_python_and_native_plans_in_bwrap() {
        let _tools = fake_tools(&["bwrap", "python3"]);
        let dir = temp_dir("native-plan");
        let sh = dir.join("Launch.sh");
        write_exec(&sh, "#!/bin/sh\necho hi\n");
        let py = dir.join("Game.py");
        write_exec(&py, "print('hi')\n");
        let native = dir.join("Runner.x86_64");
        write_exec(&native, "ELF");
        for (exe, expected) in [
            (&sh, sh.to_string_lossy().into_owned()),
            (&py, "python3".to_string()),
            (&native, native.to_string_lossy().into_owned()),
        ] {
            let req = LaunchRequest {
                game_dir: dir.clone(),
                executable: exe.clone(),
                args: vec!["arg1".into()],
                locale: Some("en_US.UTF-8".into()),
                online: false,
                raw: false,
                prefix: None,
                bwrap: BwrapOptions::default(),
            };
            let plan = build_launch_plan(&req).unwrap();
            assert!(plan.program.ends_with("bwrap"));
            let joined = plan.args.join(" ");
            assert!(joined.contains("--unshare-net"), "{joined}");
            assert!(joined.contains(&expected), "expected {expected:?} in {joined}");
            assert!(joined.ends_with("arg1"), "{joined}");
            let env: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
            assert_eq!(env["LANG"], "en_US.UTF-8");
        }
        // Non-executable shell script falls back to /bin/sh.
        std::fs::write(&sh, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sh, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let plan = build_launch_plan(&LaunchRequest {
            game_dir: dir.clone(),
            executable: sh.clone(),
            args: vec![],
            locale: None,
            online: true,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        })
        .unwrap();
        let joined = plan.args.join(" ");
        assert!(joined.contains("/bin/sh"), "{joined}");
        assert!(!joined.contains("--unshare-net"), "{joined}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_executable_or_outside_path() {
        let dir = temp_dir("reject");
        let other = temp_dir("reject-other");
        write_exec(&other.join("Other.exe"), "x");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: other.join("Other.exe"),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        assert!(build_launch_plan(&req).is_err());
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: dir.join("missing.exe"),
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        assert!(build_launch_plan(&req).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn spawns_shell_script_in_bwrap_and_redirects_to_log() {
        if resolve_tool("bwrap", &home_dir().unwrap()).is_err()
            || !Path::new("/bin/sh").is_file()
        {
            return;
        }
        let dir = temp_dir("spawn");
        let script = dir.join("hello.sh");
        write_exec(&script, "#!/bin/sh\necho sandbox-ok\n");
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: script,
            args: vec![],
            locale: Some("en_US.UTF-8".into()),
            online: false,
            raw: false,
            prefix: None,
            bwrap: BwrapOptions::default(),
        };
        let mut spawned = spawn_game(&req).unwrap();
        let log = spawned.log_file.clone();
        let status = spawned.child.wait().unwrap();
        if status.success() {
            let output = std::fs::read_to_string(&log).unwrap_or_default();
            assert!(output.contains("sandbox-ok"), "log: {output}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_bubblewrap_options_toggle_args() {
        let _tools = fake_tools(&["bwrap", "umu-run"]);
        let dir = temp_dir("bwrap-options");
        let exe = dir.join("Game.exe");
        write_exec(&exe, "MZ");
        let mut opts = BwrapOptions::default();
        opts.writable_home = true;
        opts.share_tmp = true;
        opts.x11_socket = false;
        opts.runtime_dir = false;
        opts.unshare_pid = false;
        opts.new_session = false;
        opts.die_with_parent = false;
        opts.unshare_ipc = true;
        opts.unshare_uts = true;
        let req = LaunchRequest {
            game_dir: dir.clone(),
            executable: exe,
            args: vec![],
            locale: None,
            online: false,
            raw: false,
            prefix: None,
            bwrap: opts,
        };
        let plan = build_launch_plan(&req).unwrap();
        let joined = plan.args.join(" ");
        for present in [
            "--bind /tmp /tmp",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-net",
        ] {
            assert!(joined.contains(present), "missing {present:?} in {joined}");
        }
        for absent in [
            "--die-with-parent",
            "--unshare-pid",
            "--new-session",
            "--tmpfs /tmp",
            "--ro-bind-try /tmp/.X11-unix /tmp/.X11-unix",
        ] {
            assert!(!joined.contains(absent), "unexpected {absent:?} in {joined}");
        }
        let home = home_dir().unwrap().to_string_lossy().into_owned();
        assert!(
            joined.contains(&format!("--bind {home} {home}")),
            "missing writable home bind in {joined}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

