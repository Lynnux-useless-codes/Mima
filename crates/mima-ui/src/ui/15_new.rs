impl AppState {
    fn new(cx: &mut gpui::Context<Self>, demo_mode: bool) -> Self {
        ensure_prompt_files();
        ensure_custom_theme_file();
        let settings = load_settings();
        let games_prefix_input = settings.games_prefix.clone();
        let games_prefix_edit = LineEditState::at_end(&games_prefix_input);
        let opencode_url_input = settings.opencode_url.clone();
        let opencode_url_edit = LineEditState::at_end(&opencode_url_input);
        let opencode_password_input = settings.opencode_password.clone();
        let opencode_password_edit = LineEditState::at_end(&opencode_password_input);
        let claude_url_input = settings.claude_url.clone();
        let claude_url_edit = LineEditState::at_end(&claude_url_input);
        let claude_api_key_input = settings.claude_api_key.clone();
        let claude_api_key_edit = LineEditState::at_end(&claude_api_key_input);
        apply_theme(&settings.theme);
        let (mcp_status, mcp_server) = start_mcp_server(settings.mcp_port);
        let save_knowledge = saves_file()
            .and_then(|path| match mima_core::load_save_knowledge(&path) {
                Ok(map) => Some(map),
                Err(e) => {
                    eprintln!("[mima] saves.jsonl load failed: {e}");
                    Some(BTreeMap::new())
                }
            })
            .unwrap_or_default();
        let mut state = Self {
            game_path: None,
            engine_label: "No game loaded".into(),
            engine_id: EngineId::Unsupported,
            encryption: None,
            table: None,
            groups: HashMap::new(),
            selected_file: None,
            selected_string: None,
            ai_running: false,
            pronoun_review_running: false,
            ai_done: 0,
            ai_total: 0,
            ai_denied: Vec::new(),
            ai_last_error: None,
            ai_processed: 0,
            ai_finish_at: None,
            ai_paused_at: None,
            ai_paused_total: std::time::Duration::ZERO,
            ai_control: None,
            ai_started: None,
            ai_paused: false,
            project_running: false,
            project_queue: Vec::new(),
            project_total_files: 0,
            project_index: 0,
            translations_applied: false,
            cache_mtime: None,
            translation_lock: None,
            mcp_job: None,
            mcp_external_running: false,
            project_activity: Vec::new(),
            settings,
            models: Vec::new(),
            models_status: ModelsStatus::default(),
            models_scroll: gpui::UniformListScrollHandle::new(),
            ai_usage: None,
            ai_usage_status: ModelsStatus::default(),
            analytics_events: Vec::new(),
            analytics_period: AnalyticsPeriod::Daily,
            analytics_project_filter: None,
            analytics_token_filter: TokenFilter::Both,
            mcp_status,
            mcp_server,
            mcp_port_edit: None,
            mcp_port_focus: None,
            log_line: "Pass a game folder path as argument to load a project.".into(),
            projects: load_projects(),
            projects_mtime: projects_file()
                .and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()),
            glossary: Glossary::default(),
            sim_rows: None,
            editing: None,
            edit_focus: None,
            menu: None,
            search_query: String::new(),
            search_focus: None,
            search_sel_all: false,
            selection_anchor: None,
            selected_range: None,
            search_hits: Vec::new(),
            toast: None,
            toast_seq: 0,
            table_scroll: gpui::UniformListScrollHandle::new(),
            files_scroll: gpui::UniformListScrollHandle::new(),
            scroll_drag: None,
            edit_area_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            ollama_ok: None,
            loading: false,
            demo_mode,
            system_checks: Vec::new(),
            system_checks_loaded: false,
            system_checks_loading: false,
            system_checks_at_ms: 0,
            bwrap_available: mima_core::system_check::bubblewrap_installed(),
            active_nav: NavPage::Projects,
            settings_tab: SettingsTab::Ai,
            new_project_dialog: None,
            project_settings: None,
            show_projects: false,
            project_tab: ProjectTab::Strings,
            image_scan_root: None,
            image_scan_gen: 0,
            image_loading: false,
            image_count: 0,
            image_tree: ImageDirNode::default(),
            image_rows: Vec::new(),
            image_all_files: Vec::new(),
            image_view_focus: cx.focus_handle(),
            image_expanded: HashSet::new(),
            selected_image: None,
            image_preview: None,
            image_scroll: gpui::UniformListScrollHandle::new(),
            image_text: HashMap::new(),
            image_include: HashMap::new(),
            image_exclude: HashMap::new(),
            image_history: HashMap::new(),
            image_tool: ImageTool::Box,
            image_text_loading: HashSet::new(),
            image_text_errors: HashMap::new(),
            image_translate_loading: HashSet::new(),
            image_show_ai_view: false,
            image_show_checkerboard: false,
            image_zoom: 1.0,
            image_pan: (0.0, 0.0),
            image_pan_drag: None,
            image_ai_preview_path: None,
            image_apply_busy: None,
            text_file_scan_root: None,
            text_file_loading: false,
            text_file_entries: Vec::new(),
            selected_text_file: None,
            text_file_source: String::new(),
            text_file_translation: String::new(),
            text_file_translate_loading: false,
            text_file_apply_busy: false,
            text_file_error: None,
            area_rename: None,
            glossary_edit: None,
            image_text_edit: None,
            text_style_edit: None,
            rotation_slider_dragging: false,
            rotation_track_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_stage_size: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_stage_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_frame_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            selected_ocr_item: None,
            selected_image_area: None,
            image_box_drag: None,
            save_path: None,
            save_loaded: None,
            save_rows: Vec::new(),
            save_filter: String::new(),
            save_filter_edit: LineEditState::default(),
            save_filter_focus: cx.focus_handle(),
            save_value_filter: String::new(),
            save_value_filter_edit: LineEditState::default(),
            save_value_filter_focus: cx.focus_handle(),
            save_kind_filter: SaveKindFilter::All,
            save_scroll: gpui::UniformListScrollHandle::new(),
            save_browser: None,
            save_browser_seq: 0,
            save_tree: None,
            save_tree_seq: 0,
            pending_save_load: None,
            save_knowledge,
            save_history: load_save_history(),
            save_nested_view: true,
            save_scope: Vec::new(),
            save_tree_dirty: false,
            save_add_modal: None,
            save_explain_seq: 0,
            save_explain_job: None,
            save_field_modal: None,
            save_fields_modal: None,
            save_note_edit: None,
            cheat_games: load_cheat_games(),
            cheat_search: String::new(),
            cheat_search_edit: LineEditState::default(),
            cheat_search_focus: cx.focus_handle(),
            cheat_selected: None,
            cheat_selected_engine: EngineId::Unsupported,
            cheat_selected_save: None,
            cheat_selected_save_from_prefix: false,
            cheat_selected_exists: false,
            cheat_installing: None,
            cheat_hovered: None,
            cheat_engine_filter: CheatEngineFilter::All,
            cheat_last_launch: None,
            cheat_executables: Vec::new(),
            cheat_launch_options_open: false,
            cheat_exe_dropdown_open: false,
            cheat_locale_dropdown_open: false,
            cheat_locale_scroll: gpui::UniformListScrollHandle::new(),
            cheat_game_process: None,
            games_prefix_input,
            games_prefix_edit,
            games_prefix_focus: cx.focus_handle(),
            opencode_url_input,
            opencode_url_edit,
            opencode_url_focus: cx.focus_handle(),
            opencode_password_input,
            opencode_password_edit,
            opencode_password_focus: cx.focus_handle(),
            claude_url_input,
            claude_url_edit,
            claude_url_focus: cx.focus_handle(),
            claude_api_key_input,
            claude_api_key_edit,
            claude_api_key_focus: cx.focus_handle(),
        };
        if std::path::Path::new(DEFAULT_SAVE_PATH).is_file() {
            let _ = state.load_save_sync(std::path::Path::new(DEFAULT_SAVE_PATH), cx);
        }
        if let Some(path) = state.cheat_games.first().map(|g| g.path.clone()) {
            state.select_cheat_game(path, false, cx);
        }
        state
    }

    /// "+ New Project": open the project form. The folder picker fills the
    /// path; Create adds the project and starts extraction.
    fn new_project(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.loading {
            return;
        }
        let name_focus = cx.focus_handle();
        name_focus.focus(w);
        self.new_project_dialog = Some(NewProjectDraft {
            name: String::new(),
            name_edit: LineEditState::default(),
            path: None,
            source_lang: self.settings.source_lang.clone(),
            target_lang: self.settings.target_lang.clone(),
            style: "default".into(),
            name_focus,
        });
        cx.notify();
    }

    fn pick_new_project_folder(&mut self, cx: &mut gpui::Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Select game root folder")
            .pick_folder();

        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(folder) = dialog.await else { return };
                let path = folder.path().to_path_buf();
                let root = resolve_game_root(&path);
                let auto_name = if root == path {
                    root.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                } else {
                    root.parent()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                }
                .unwrap_or_else(|| "Project".into());
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        if draft.name.trim().is_empty() {
                            draft.name = auto_name;
                            draft.name_edit.reset(&draft.name);
                        }
                        draft.path = Some(path);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Replace the Save Editor's loaded save and rebuild its editable rows.
    fn set_loaded_save(
        &mut self,
        path: String,
        loaded: mima_core::LoadedSave,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(job) = self.save_explain_job.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.save_field_modal = None;
        self.save_fields_modal = None;
        self.save_note_edit = None;
        let n = loaded.entries.len();
        self.save_rows = loaded
            .entries
            .iter()
            .map(|entry| {
                let text = mima_core::save_entry_text(&loaded.root, entry);
                SaveRowState {
                    entry: entry.clone(),
                    edit: LineEditState::at_end(&text),
                    text,
                    bool_value: mima_core::save_entry_bool(&loaded.root, entry)
                        .unwrap_or(false),
                    dirty: false,
                    focus: cx.focus_handle(),
                }
            })
            .collect();
        self.save_filter.clear();
        self.save_filter_edit.reset("");
        self.save_value_filter.clear();
        self.save_value_filter_edit.reset("");
        self.save_kind_filter = SaveKindFilter::All;
        self.save_scroll = gpui::UniformListScrollHandle::new();
        self.save_scope.clear();
        self.save_tree_dirty = false;
        self.save_add_modal = None;
        self.save_path = Some(path.clone());
        self.save_loaded = Some(loaded);
        self.save_browser = None;
        if std::path::Path::new(&path).is_file() {
            self.save_history
                .record_file(&normalize_history_path(&path));
            save_save_history(&self.save_history);
        }
        self.log(format!("Loaded {n} save values from {path}"));
    }

    /// Read, parse, and display a save file synchronously.
    fn load_save_sync(
        &mut self,
        path: &std::path::Path,
        cx: &mut gpui::Context<Self>,
    ) -> Result<usize, String> {
        let loaded = mima_core::load_save_path(path)?;
        let n = loaded.entries.len();
        self.set_loaded_save(path.to_string_lossy().into_owned(), loaded, cx);
        Ok(n)
    }

}
