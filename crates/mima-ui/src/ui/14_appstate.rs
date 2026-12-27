struct AppState {
    game_path: Option<String>,
    engine_label: String,
    engine_id: EngineId,
    /// Detected archive protection for the loaded game (e.g. `Protected XP3`).
    encryption: Option<String>,
    table: Option<mima_core::StringTable>,
    groups: HashMap<String, Vec<usize>>,
    selected_file: Option<String>,
    selected_string: Option<usize>,
    ai_running: bool,
    pronoun_review_running: bool,
    ai_done: usize,
    ai_total: usize,
    /// Source previews of strings refused/denied by the provider in this run.
    ai_denied: Vec<String>,
    /// Last non-denial batch error in this run (shown if nothing translated).
    ai_last_error: Option<String>,
    /// Strings whose batch has finished (successful or not), used for ETA.
    ai_processed: usize,
    /// Wall-clock estimate of when the current run will finish. Kept as a
    /// deadline so the countdown ticks down between batch completions.
    ai_finish_at: Option<std::time::Instant>,
    /// Start of the current pause, and paused time so far, so pauses do not
    /// inflate the elapsed/ETA numbers.
    ai_paused_at: Option<std::time::Instant>,
    ai_paused_total: std::time::Duration,
    ai_control: Option<std::sync::Arc<mima_core::translate::TranslateControl>>,
    ai_started: Option<std::time::Instant>,
    ai_paused: bool,
    project_running: bool,
    project_queue: Vec<String>,
    project_total_files: usize,
    project_index: usize,
    /// True when the current translations have been written into the game
    /// files and the originals are kept in the project backup folder.
    translations_applied: bool,
    /// mtime of the current project's strings cache, for detecting writes by
    /// the embedded MCP server.
    cache_mtime: Option<std::time::SystemTime>,
    /// Last seen mtime of projects.json (to notice MCP-created projects).
    projects_mtime: Option<std::time::SystemTime>,
    /// Held while this app is translating, so MCP jobs cannot start too.
    translation_lock: Option<mima_core::TranslationLock>,
    /// Active MCP-started job for the current project (shown in the header).
    mcp_job: Option<McpJobView>,
    /// Whether the current project's translation lock existed on the last tick.
    mcp_external_running: bool,
    /// Last observed "translation running" state per project, for repainting
    /// dashboard icons when a background/MCP job starts or finishes.
    project_activity: Vec<bool>,
    settings: Settings,
    models: Vec<ProviderModel>,
    models_status: ModelsStatus,
    models_scroll: gpui::UniformListScrollHandle,
    /// Usage/plan info for the active provider (OpenCode Go meters and local
    /// session token stats).
    ai_usage: Option<ProviderUsage>,
    ai_usage_status: ModelsStatus,
    /// Local-only analytics events loaded from `analytics.jsonl`.
    analytics_events: Vec<AnalyticsEvent>,
    analytics_period: AnalyticsPeriod,
    analytics_project_filter: Option<String>,
    analytics_token_filter: TokenFilter,
    mcp_status: McpStatus,
    mcp_server: Option<mima_mcp::ServerHandle>,
    mcp_port_edit: Option<String>,
    mcp_port_focus: Option<gpui::FocusHandle>,
    log_line: String,
    projects: Vec<ProjectEntry>,
    glossary: Glossary,
    /// Diagnostic override: when set, the table shows only these string indices.
    sim_rows: Option<Vec<usize>>,
    editing: Option<EditState>,
    edit_focus: Option<gpui::FocusHandle>,
    menu: Option<ContextMenuState>,
    search_query: String,
    search_focus: Option<gpui::FocusHandle>,
    search_sel_all: bool,
    selection_anchor: Option<usize>,
    selected_range: Option<(usize, usize)>,
    /// (file, matching string indices) when a search is active.
    search_hits: Vec<(String, Vec<usize>)>,
    toast: Option<Toast>,
    toast_seq: u64,
    table_scroll: gpui::UniformListScrollHandle,
    files_scroll: gpui::UniformListScrollHandle,
    /// Active scrollbar drag, if any (renders a full-window move catcher).
    scroll_drag: Option<ScrollDrag>,
    edit_area_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Last known Ollama reachability (None = not checked yet).
    ollama_ok: Option<bool>,
    loading: bool,
    /// `--demo`: ephemeral session using the temporary demo game and project
    /// cache so nothing is left behind after closing Mima.
    demo_mode: bool,
    /// Last System Check results (tools, provider, fonts, storage).
    system_checks: Vec<CheckItem>,
    system_checks_loaded: bool,
    system_checks_loading: bool,
    system_checks_at_ms: u64,
    /// True when Bubblewrap is present/working enough for sandboxed Cheats
    /// launches; when false, offline/sandbox controls show "(disabled: ...)".
    bwrap_available: bool,
    active_nav: NavPage,
    settings_tab: SettingsTab,
    new_project_dialog: Option<NewProjectDraft>,
    project_settings: Option<ProjectSettingsDraft>,
    show_projects: bool,
    /// Sidebar tab in the project editor (Strings or Images).
    project_tab: ProjectTab,
    /// Game root the current image scan/result belongs to.
    image_scan_root: Option<String>,
    /// Monotonic token so stale background scans are ignored.
    image_scan_gen: u64,
    image_loading: bool,
    image_count: usize,
    image_tree: ImageDirNode,
    image_rows: Vec<ImageTreeRow>,
    /// All image file paths in sorted order, used by arrow-key navigation
    /// even when their folders are collapsed in the tree.
    image_all_files: Vec<String>,
    /// Focus handle for keyboard shortcuts in the image viewer.
    image_view_focus: gpui::FocusHandle,
    image_expanded: HashSet<String>,
    selected_image: Option<String>,
    image_preview: Option<ImagePreviewState>,
    image_scroll: gpui::UniformListScrollHandle,
    /// Extracted OCR text regions per relative image path.
    image_text: HashMap<String, Vec<ImageTextRegion>>,
    /// User-drawn areas that must be checked for text.
    image_include: HashMap<String, Vec<ImageMaskRegion>>,
    /// User-drawn areas hidden from the AI and protected from edits.
    image_exclude: HashMap<String, Vec<ImageMaskRegion>>,
    /// Undo/redo history for image editing actions, keyed by relative path.
    image_history: HashMap<String, ImageEditHistory>,
    image_tool: ImageTool,
    image_text_loading: HashSet<String>,
    image_text_errors: HashMap<String, String>,
    image_translate_loading: HashSet<String>,
    image_show_ai_view: bool,
    image_show_checkerboard: bool,
    image_zoom: f32,
    image_pan: (f32, f32),
    image_pan_drag: Option<ImagePanDrag>,
    image_ai_preview_path: Option<PathBuf>,
    image_apply_busy: Option<String>,
    /// Text files tab: loose readme/manual documents translated whole-file.
    text_file_scan_root: Option<String>,
    text_file_loading: bool,
    text_file_entries: Vec<mima_core::textfiles::TextFileEntry>,
    selected_text_file: Option<String>,
    text_file_source: String,
    text_file_translation: String,
    text_file_translate_loading: bool,
    text_file_apply_busy: bool,
    text_file_error: Option<String>,
    area_rename: Option<AreaRenameState>,
    glossary_edit: Option<GlossaryEditState>,
    image_text_edit: Option<ImageTextEditState>,
    text_style_edit: Option<TextStyleEditState>,
    rotation_slider_dragging: bool,
    rotation_track_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Measured size of the image preview stage (updated at prepaint), used
    /// to size the preview and tooltip boxes with the exact same rectangle.
    image_stage_size: std::rc::Rc<std::cell::Cell<Option<(f32, f32)>>>,
    image_stage_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Bounds of the displayed image frame (updated at prepaint), for mapping
    /// drag positions back to image coordinates.
    image_frame_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Selected OCR result for the current image (click a result to select).
    selected_ocr_item: Option<usize>,
    /// Selected check/hide area for the current image: `(is_check, index)`.
    selected_image_area: Option<(bool, usize)>,
    image_box_drag: Option<ImageBoxDrag>,
    /// Save Editor: loaded JSON save, its editable rows, and filters.
    save_path: Option<String>,
    save_loaded: Option<mima_core::LoadedSave>,
    save_rows: Vec<SaveRowState>,
    save_filter: String,
    save_filter_edit: LineEditState,
    save_filter_focus: gpui::FocusHandle,
    save_value_filter: String,
    save_value_filter_edit: LineEditState,
    save_value_filter_focus: gpui::FocusHandle,
    save_kind_filter: SaveKindFilter,
    save_scroll: gpui::UniformListScrollHandle,
    save_browser: Option<SaveBrowserState>,
    save_browser_seq: u64,
    /// Folder pinned in the Save Editor sidebar for quick file switching.
    save_tree: Option<SaveTreeState>,
    save_tree_seq: u64,
    /// Save path waiting for unsaved-changes confirmation.
    pending_save_load: Option<String>,
    /// Persisted field notes + AI explanations from `saves.jsonl`.
    save_knowledge: BTreeMap<String, mima_core::SaveFieldKnowledge>,
    save_history: SaveHistory,
    save_nested_view: bool,
    save_scope: Vec<mima_core::SaveKey>,
    save_tree_dirty: bool,
    save_add_modal: Option<SaveAddModalState>,
    save_explain_seq: u64,
    save_explain_job: Option<SaveExplainJobState>,
    save_field_modal: Option<SaveFieldModalState>,
    save_fields_modal: Option<SaveFieldsModalState>,
    save_note_edit: Option<SaveNoteEditState>,
    /// Cheats tab: remembered game folders and selected game state.
    cheat_games: Vec<CheatGameEntry>,
    cheat_search: String,
    cheat_search_edit: LineEditState,
    cheat_search_focus: gpui::FocusHandle,
    cheat_selected: Option<String>,
    cheat_selected_engine: EngineId,
    cheat_selected_save: Option<String>,
    cheat_selected_save_from_prefix: bool,
    cheat_selected_exists: bool,
    /// (game path, cheat id, install) while a cheat install/uninstall runs off the UI thread.
    cheat_installing: Option<(String, String, bool)>,
    cheat_hovered: Option<String>,
    cheat_engine_filter: CheatEngineFilter,
    cheat_last_launch: Option<CheatLaunchReport>,
    cheat_executables: Vec<String>,
    cheat_launch_options_open: bool,
    cheat_exe_dropdown_open: bool,
    cheat_locale_dropdown_open: bool,
    cheat_locale_scroll: gpui::UniformListScrollHandle,
    cheat_game_process: Option<CheatGameProcess>,
    /// Settings → Games default prefix input buffer + editor state.
    games_prefix_input: String,
    games_prefix_edit: LineEditState,
    games_prefix_focus: gpui::FocusHandle,
    /// Settings → OpenCode server URL and password input buffers.
    opencode_url_input: String,
    opencode_url_edit: LineEditState,
    opencode_url_focus: gpui::FocusHandle,
    opencode_password_input: String,
    opencode_password_edit: LineEditState,
    opencode_password_focus: gpui::FocusHandle,
    /// Settings → Claude API base URL and API key input buffers.
    claude_url_input: String,
    claude_url_edit: LineEditState,
    claude_url_focus: gpui::FocusHandle,
    claude_api_key_input: String,
    claude_api_key_edit: LineEditState,
    claude_api_key_focus: gpui::FocusHandle,
}

