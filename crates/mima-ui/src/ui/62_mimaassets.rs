struct MimaAssets;

impl gpui::AssetSource for MimaAssets {
    fn load(
        &self,
        path: &str,
    ) -> anyhow::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        // GPUI rasterizes SVG images at twice their intrinsic width/height.
        // These icons are authored in a 48px viewBox but displayed at 26px
        // (nav) or 32px (cards); keeping the intrinsic size at the display
        // size makes the texture a clean 2x supersample instead of a blurry
        // 3–4x downsample.
        let (base_path, size_override) = match path.rsplit_once('@') {
            Some((base, size)) => match size.parse::<u32>() {
                Ok(size) if size > 0 => (base, Some(size)),
                _ => (path, None),
            },
            None => (path, None),
        };
        let (svg, default_px): (&'static str, u32) = match base_path {
            "assets/svgs/projects-grid.svg" => (
                include_str!("../../../../assets/svgs/projects-grid.svg"),
                26,
            ),
            "assets/svgs/floppy-pencil.svg" => (
                include_str!("../../../../assets/svgs/floppy-pencil.svg"),
                26,
            ),
            "assets/svgs/image.svg" => (
                include_str!("../../../../assets/svgs/image.svg"),
                32,
            ),
            "assets/svgs/analythics.svg" => (
                include_str!("../../../../assets/svgs/analythics.svg"),
                26,
            ),
            "assets/svgs/settings.svg" => (
                include_str!("../../../../assets/svgs/settings.svg"),
                26,
            ),
            "assets/svgs/cheats.svg" => (
                include_str!("../../../../assets/svgs/cheats.svg"),
                26,
            ),
            "assets/svgs/search.svg" => (
                include_str!("../../../../assets/svgs/search.svg"),
                20,
            ),
            "assets/svgs/glossary.svg" => (
                include_str!("../../../../assets/svgs/glossary.svg"),
                26,
            ),
            "assets/svgs/encryption.svg" => (
                include_str!("../../../../assets/svgs/encryption.svg"),
                18,
            ),
            "assets/svgs/floppy-base.svg" => (
                include_str!("../../../../assets/svgs/floppy-base.svg"),
                22,
            ),
            "assets/svgs/folder-base.svg" => (
                include_str!("../../../../assets/svgs/folder-base.svg"),
                32,
            ),
            "assets/svgs/folder-warning.svg" => (
                include_str!("../../../../assets/svgs/folder-warning.svg"),
                32,
            ),
            "assets/svgs/folder-open.svg" => (
                include_str!("../../../../assets/svgs/folder-open.svg"),
                32,
            ),
            "assets/svgs/folder-check.svg" => (
                include_str!("../../../../assets/svgs/folder-check.svg"),
                32,
            ),
            "assets/svgs/project-remove.svg" => (
                include_str!("../../../../assets/svgs/project-remove.svg"),
                22,
            ),
            "assets/svgs/trash-bin.svg" => (
                include_str!("../../../../assets/svgs/trash-bin.svg"),
                22,
            ),
            _ => return Ok(None),
        };
        let display_px = size_override.unwrap_or(default_px);
        let needle = r#"width="48" height="48""#;
        if svg.contains(needle) {
            let sized = svg.replacen(
                needle,
                &format!(r#"width="{display_px}" height="{display_px}""#),
                1,
            );
            return Ok(Some(std::borrow::Cow::Owned(sized.into_bytes())));
        }
        Ok(Some(std::borrow::Cow::Borrowed(svg.as_bytes())))
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<gpui::SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let demo_mode = args.iter().skip(1).any(|arg| arg == "--demo");
    let game_path = if demo_mode {
        None
    } else {
        args.get(1).cloned()
    };

    // Demo sessions are ephemeral: clean stale leftovers from older builds or
    // crashed sessions, suppress local analytics, and create a fresh temp game.
    mima_core::demo::cleanup_stale_demo_artifacts();
    cleanup_demo_projects_on_disk();
    if demo_mode {
        mima_core::analytics::set_demo_mode(true);
    }
    let (demo_path, demo_error) = if demo_mode {
        match mima_core::demo::create_demo_session() {
            Ok(path) => (Some(path), None),
            Err(e) => {
                eprintln!("[mima] demo game failed: {e}");
                (None, Some(format!("{e}")))
            }
        }
    } else {
        (None, None)
    };

    Application::new().with_assets(MimaAssets).run(move |cx: &mut App| {
        let cleanup_root = demo_path.clone();
        cx.on_window_closed(move |cx| {
            if let Some(root) = &cleanup_root {
                mima_core::demo::remove_demo_session(root);
                cleanup_demo_projects_on_disk();
            }
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let opts = WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            // Fixed size until GPUI's Vulkan surface reconfigure issue on
            // resize is resolved (blade panics with ERROR_EXTENSION_NOT_PRESENT).
            is_resizable: false,
            app_id: Some("mima".into()),
            window_min_size: Some(size(px(960.), px(600.))),
            ..Default::default()
        };

        let demo_path_for_window = demo_path.clone();
        let demo_error_for_window = demo_error.clone();
        let game_path_for_window = game_path.clone();
        cx.open_window(opts, move |_window, cx| {
            cx.new(move |ctx: &mut gpui::Context<AppState>| {
                let mut state = AppState::new(ctx, demo_mode);
                if demo_mode {
                    if let Some(path) = demo_path_for_window.clone() {
                        state.open_path(path, ctx);
                        state.toast(
                            ToastKind::Info,
                            "Demo mode — temporary demo files/translations are removed when Mima closes",
                            ctx,
                        );
                    } else if let Some(err) = demo_error_for_window.clone() {
                        state.log(format!("Demo game failed: {err}"));
                        state.toast(
                            ToastKind::Error,
                            format!("Demo game failed: {err}"),
                            ctx,
                        );
                    }
                } else if let Some(path) = game_path_for_window.clone() {
                    state.open_path(PathBuf::from(path), ctx);
                }
                if std::env::var("MIMA_SIM_FILES").is_ok() {
                    state.sim_files(ctx);
                }
                if std::env::var("MIMA_SIM_STRINGS").is_ok() {
                    state.sim_strings(ctx);
                }
                if std::env::var("MIMA_SIM_EDIT").is_ok() {
                    state.sim_edit(ctx);
                }
                if std::env::var("MIMA_SIM_MENU").is_ok() {
                    state.sim_menu(ctx);
                }
                if std::env::var("MIMA_SIM_TRANSLATE").is_ok() {
                    state.sim_translate(ctx);
                }
                if std::env::var("MIMA_SIM_NEW_PROJECT").is_ok() {
                    state.sim_new_project(ctx);
                }
                if std::env::var("MIMA_SIM_PROJECT_SETTINGS").is_ok() {
                    state.sim_project_settings(ctx);
                }
                if std::env::var("MIMA_SIM_SAVE_PROJECT_SETTINGS").is_ok() {
                    state.sim_project_settings(ctx);
                    if let Some(draft) = state.project_settings.as_mut() {
                        draft.source_override = Some("Korean".into());
                        draft.target_override = Some("French".into());
                        draft.style_override = Some("localized".into());
                    }
                    state.save_project_settings(ctx);
                }
                if let Ok(path) = std::env::var("MIMA_SIM_CREATE_PROJECT") {
                    state.sim_create_project(PathBuf::from(path), ctx);
                }
                if std::env::var("MIMA_SIM_GLOSSARY").is_ok() {
                    state.active_nav = NavPage::Glossary;
                }
                if std::env::var("MIMA_SIM_SAVE_EDITOR").is_ok() {
                    state.active_nav = NavPage::SaveEditor;
                }
                state.ensure_save_tree_for_current(ctx);
                if state.save_tree.is_none() {
                    state.restore_recent_save_folder(ctx);
                }
                state.start_ollama_watch(ctx);
                state.start_scroll_watch(ctx);
                state.start_ui_tick(ctx);
                state
            })
        })
        .expect("failed to open window");
    });
}

