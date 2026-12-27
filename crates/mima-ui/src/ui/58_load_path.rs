/// Detect engine and extract strings on a background thread, then apply the
/// result to the AppState on the main thread.
async fn load_path(this: gpui::WeakEntity<AppState>, cx: &mut gpui::AsyncApp, path: PathBuf) {
    eprintln!("[mima] load: picked {}", path.display());
    let _ = this.update(cx, |state: &mut AppState, cx| {
        state.loading = true;
        state.log(format!("Loading {}…", path.display()));
        cx.notify();
    });

    // Snapshot project metadata so the background task can resolve which
    // project (and therefore which cache folder) this game belongs to.
    let (known, cache_location): (Vec<(String, String, bool)>, CacheLocation) = this
        .upgrade()
        .and_then(|e| {
            e.read_with(&*cx, |state: &AppState, _| {
                (
                    state
                        .projects
                        .iter()
                        .map(|p| (p.id.clone(), p.path.clone(), p.translate_plugins))
                        .collect::<Vec<_>>(),
                    state.cache_target(),
                )
            })
            .ok()
        })
        .unwrap_or_default();

    let result = cx
        .background_spawn(async move {
            let root = resolve_game_root(&path);
            eprintln!("[mima] load: resolved root {}", root.display());
            let engine = detect_engine(&root);
            eprintln!("[mima] load: engine {:?}", engine);
            if engine == EngineId::Unsupported {
                return Err(anyhow::anyhow!(
                    "no supported game found in {} (RPG Maker MV/MZ data/System.json, KiriKiri *.xp3, Ren'Py game/ scripts, TyranoScript resources/app.asar / data/scenario/*.ks, LiveMaker game.dat VFF, or Artemis PF8 *.pfs)",
                    path.display()
                ));
            }
            let root_str = root.to_string_lossy().into_owned();
            let (id, translate_plugins) = known
                .iter()
                .find(|(_, p, _)| p == &root_str)
                .map(|(id, _, plugins)| (id.clone(), *plugins))
                .or_else(|| {
                    project_id_on_disk(&root_str).map(|id| {
                        let plugins = load_projects()
                            .into_iter()
                            .find(|p| p.id == id)
                            .map(|p| p.translate_plugins)
                            .unwrap_or(false);
                        (id, plugins)
                    })
                })
                .unwrap_or_else(|| (new_project_id(), false));
            let data_dir = root.join("data");
            let cache = prepare_cache_path(&id, Some(&root_str), cache_location);
            eprintln!("[mima] load: project id {id} cache {:?}", cache);
            let is_fresh = |cache_path: &std::path::Path| {
                if engine == EngineId::Kirikiri {
                    cache_fresh_kirikiri(cache_path, &root, translate_plugins)
                } else if engine == EngineId::RenPy {
                    cache_fresh_renpy(cache_path, &root, translate_plugins)
                } else if engine == EngineId::TyranoScript {
                    cache_fresh_tyrano(cache_path, &root, translate_plugins)
                } else if engine == EngineId::LiveMaker {
                    cache_fresh_livemaker(cache_path, &root, translate_plugins)
                } else if engine == EngineId::Artemis {
                    cache_fresh_artemis(cache_path, &root, translate_plugins)
                } else {
                    cache_fresh(cache_path, &data_dir, translate_plugins)
                }
            };

            // Fast path: reuse this project's JSONL cache if the game data
            // is unchanged.
            if let Some(cache_path) = &cache {
                if is_fresh(cache_path) {
                    match load_cache(cache_path) {
                        Ok(table) => {
                            eprintln!(
                                "[mima] load: cache hit ({}) — {} strings",
                                cache_path.display(),
                                table.strings.len()
                            );
                            return Ok((engine.label().to_string(), table, root, true, id));
                        }
                        Err(e) => {
                            eprintln!("[mima] load: cache unusable ({e}), re-extracting")
                        }
                    }
                }
            }

            // Migrate a legacy per-game cache (hash-named) if present.
            if let Some(legacy) = cache_file_for(&root) {
                if is_fresh(&legacy) {
                    if let Ok(table) = load_cache(&legacy) {
                        eprintln!("[mima] load: migrated legacy cache");
                        if let Some(cache_path) = &cache {
                            let _ = save_cache(cache_path, &table, translate_plugins);
                        }
                        return Ok((engine.label().to_string(), table, root, true, id));
                    }
                }
            }

            // Any older cache (previous extractor version or an updated game)
            // is merged into the fresh extraction so translations and original
            // sources survive.
            let mut previous = cache.as_ref().and_then(|p| load_cache(p).ok());
            if previous.is_none() {
                previous = cache_file_for(&root).and_then(|p| load_cache(&p).ok());
            }

            // Slow path: extract, then write the cache for next time.
            let extracted = match engine {
                EngineId::Kirikiri => extract_kirikiri(&root),
                EngineId::RenPy => extract_renpy(&root),
                EngineId::TyranoScript => extract_tyrano(&root),
                EngineId::LiveMaker => extract_livemaker(&root),
                EngineId::Artemis => extract_artemis(&root),
                _ => extract_rpgm_opts(
                    &root,
                    ExtractOptions {
                        translate_plugins,
                        backup_dir: backup_dir_for(
                            &id,
                            Some(&root_str),
                            cache_location,
                        ),
                    },
                ),
            };
            match extracted {
                Ok(mut table) => {
                    if let Some(prev) = previous.take() {
                        merge_previous(&mut table, &prev);
                    }
                    mima_core::cleanup_table(&mut table);
                    if let Some(cache_path) = &cache {
                        if let Err(e) = save_cache(cache_path, &table, translate_plugins) {
                            eprintln!("[mima] load: cache save failed: {e}");
                        } else {
                            eprintln!("[mima] load: cache written ({})", cache_path.display());
                        }
                    }
                    Ok((engine.label().to_string(), table, root, false, id))
                }
                Err(e) => Err(e),
            }
        })
        .await;

    let mut result = result;
    if let Ok((_, table, _, _, _)) = &mut result {
        prune_unsupported(table);
    }

    match &result {
        Ok((label, table, _, cached, _)) => eprintln!(
            "[mima] load: OK {} — {} strings{}",
            label,
            table.strings.len(),
            if *cached { " (cached)" } else { "" }
        ),
        Err(e) => eprintln!("[mima] load: FAILED {e}"),
    }

    let _ = this.update(cx, |state: &mut AppState, cx| {
        match result {
            Ok((label, table, root, cached, id)) => {
                let path_str = root.to_string_lossy().into_owned();
                let name = root
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Project".into());
                let translated = table
                    .strings
                    .iter()
                    .filter(|s| !s.translation.as_deref().unwrap_or("").is_empty())
                    .count();
                let project_id = id.clone();
                let encryption = table.encryption.clone();
                let applied = state.backup_dir(&project_id)
                    .map(|dir| mima_core::is_applied(&dir))
                    .unwrap_or(false);

                // Upsert the project entry (keeping a pre-existing id so the
                // cache folder stays put).
                match state.projects.iter_mut().find(|e| e.path == path_str) {
                    Some(existing) => {
                        if existing.id.is_empty() {
                            existing.id = id.clone();
                        }
                        if existing.name.trim().is_empty() {
                            existing.name = name;
                        }
                        existing.engine = label.clone();
                        existing.encryption = encryption.clone();
                        existing.strings = table.strings.len();
                        existing.translated = translated;
                    }
                    None => state.projects.push(ProjectEntry {
                        id,
                        name,
                        path: path_str.clone(),
                        engine: label.clone(),
                        encryption: encryption.clone(),
                        strings: table.strings.len(),
                        translated,
                        source_lang: None,
                        target_lang: None,
                        style: None,
                        translate_plugins: false,
                        force_tyrano_replace: false,
                    }),
                }
                save_projects(&state.projects);

                let mut glossary = state
                    .glossary_path(&project_id)
                    .and_then(|p| load_glossary(&p).ok())
                    .unwrap_or_default();
                if mima_core::glossary::sync_from_translations(
                    &mut glossary,
                    &table.strings,
                ) > 0
                {
                    if let Some(path) = state.glossary_path(&project_id) {
                        if let Err(e) = save_glossary(&path, &glossary) {
                            eprintln!("[mima] glossary sync save failed: {e}");
                        }
                    }
                }
                state.glossary = glossary;

                state.game_path = Some(path_str);
                state.engine_label = label;
                state.encryption = encryption;
                state.translations_applied = applied;
                state.engine_id = match state.engine_label.as_str() {
                    "RPG Maker MZ" => EngineId::RpgMakerMz,
                    "RPG Maker MV" => EngineId::RpgMakerMv,
                    "KiriKiri" => EngineId::Kirikiri,
                    "Ren'Py" => EngineId::RenPy,
                    "TyranoScript" => EngineId::TyranoScript,
                    "LiveMaker" => EngineId::LiveMaker,
                    "Artemis" => EngineId::Artemis,
                    _ => EngineId::Unsupported,
                };
                state.groups = group_by_file(&table.strings);
                let mut files: Vec<_> = state.groups.keys().cloned().collect();
                files.sort();
                state.selected_file = files.first().cloned();
                if let Ok(f) = std::env::var("MIMA_SIM_FILE") {
                    if state.groups.contains_key(&f) {
                        state.selected_file = Some(f);
                    }
                }
                state.log(format!(
                    "Loaded {} strings from {} files{}",
                    table.strings.len(),
                    files.len(),
                    if cached { " (from cache)" } else { "" }
                ));
                state.table = Some(table);
                state.cache_mtime = state.cache_path(&project_id)
                    .and_then(|p| std::fs::metadata(&p).ok())
                    .and_then(|m| m.modified().ok());
                state.editing = None;
                state.selected_range = None;
                state.selection_anchor = None;
                state.project_tab = ProjectTab::Strings;
                state.image_scan_gen = state.image_scan_gen.wrapping_add(1);
                state.image_scan_root = None;
                state.image_loading = false;
                state.image_count = 0;
                state.image_tree = ImageDirNode::default();
                state.image_rows.clear();
                state.image_expanded.clear();
                state.selected_image = None;
                state.image_preview = None;
                state.image_scroll = gpui::UniformListScrollHandle::new();
                state.image_text.clear();
                state.image_include.clear();
                state.image_exclude.clear();
                state.image_history.clear();
                state.image_text_loading.clear();
                state.image_text_errors.clear();
                state.image_translate_loading.clear();
                state.image_show_ai_view = false;
                state.image_zoom = 1.0;
                state.image_pan = (0.0, 0.0);
                state.image_pan_drag = None;
                state.image_ai_preview_path = None;
                state.image_apply_busy = None;
                state.text_file_scan_root = None;
                state.text_file_loading = false;
                state.text_file_entries.clear();
                state.selected_text_file = None;
                state.text_file_source.clear();
                state.text_file_translation.clear();
                state.text_file_translate_loading = false;
                state.text_file_apply_busy = false;
                state.text_file_error = None;
                state.pronoun_review_running = false;
                state.area_rename = None;
                state.glossary_edit = None;
                state.image_text_edit = None;
                state.text_style_edit = None;
                state.rotation_slider_dragging = false;
                state.selected_ocr_item = None;
                state.selected_image_area = None;
                state.image_box_drag = None;
                state.image_tool = ImageTool::Box;
                if let Some(images_path) = state.images_cache_path(&project_id) {
                    if let Ok(records) =
                        mima_core::images::load_images_cache(&images_path)
                    {
                        for record in records {
                            if !record.texts.is_empty() {
                                state.image_text.insert(record.key.clone(), record.texts);
                            }
                            if !record.include.is_empty() {
                                state
                                    .image_include
                                    .insert(record.key.clone(), record.include);
                            }
                            if !record.exclude.is_empty() {
                                state
                                    .image_exclude
                                    .insert(record.key.clone(), record.exclude);
                            }
                        }
                    }
                }
                if let Ok(query) = std::env::var("MIMA_SIM_SEARCH") {
                    state.search_query = query;
                    state.run_search();
                }
                if std::env::var("MIMA_SIM_RANGE_MENU").is_ok() {
                    if let Some(f) = state.selected_file.clone() {
                        if let Some(v) = state.groups.get(&f).cloned() {
                            if v.len() >= 3 {
                                let a = v[0];
                                let b = v[2];
                                state.selected_range = Some((a, b));
                                state.selection_anchor = Some(a);
                                state.selected_string = Some(b);
                                state.menu = Some(ContextMenuState {
                                    target: MenuTarget::StringRange(a, b),
                                    x: 430.0,
                                    y: 200.0,
                                    submenu_open: true,
                                });
                            }
                        }
                    }
                }
                if std::env::var("MIMA_SIM_TRANSLATE_MENU").is_ok() {
                    state.menu = Some(ContextMenuState {
                        target: MenuTarget::TranslateButton,
                        x: 1500.0,
                        y: 100.0,
                        submenu_open: false,
                    });
                }
                state.show_projects = false;
                state.active_nav = if std::env::var("MIMA_SIM_GLOSSARY").is_ok() {
                    NavPage::Glossary
                } else if std::env::var("MIMA_SIM_SETTINGS").is_ok() {
                    NavPage::Settings
                } else {
                    NavPage::Projects
                };
            }
            Err(e) => {
                state.log(format!("Load failed: {e}"));
                state.toast(ToastKind::Error, format!("Load failed: {e}"), cx);
            }
        }
        state.loading = false;
        cx.notify();
    });
}

// ─── Render ──────────────────────────────────────────────────────────────

