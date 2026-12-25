/// Two-letter code shown next to the project title.
fn lang_code(name: &str) -> &'static str {
    match name {
        "Japanese" => "JA",
        "Chinese" => "ZH",
        "Korean" => "KO",
        "English" => "EN",
        "Russian" => "RU",
        "Spanish" => "ES",
        "Portuguese" => "PT",
        "French" => "FR",
        "German" => "DE",
        "Italian" => "IT",
        _ => "??",
    }
}

/// Use the CJK font only for strings that actually contain CJK, so Latin
/// text keeps GPUI's normal UI font instead of the thin CJK Latin face.
trait CjkFontExt {
    fn cjk_font_for(self, text: &str) -> Self;
}

impl<T: gpui::Styled> CjkFontExt for T {
    fn cjk_font_for(self, text: &str) -> Self {
        if needs_cjk_font(text) {
            self.font_family(UI_FONT)
        } else {
            self
        }
    }
}

// ─── App State ────────────────────────────────────────────────────────────

/// A remembered project on the dashboard. Persisted to ~/.config/Mima/projects.json.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct ProjectEntry {
    /// Stable project id (CUID-like). Owns the project's cache folder.
    #[serde(default)]
    id: String,
    name: String,
    path: String,
    engine: String,
    /// Detected archive protection (e.g. `Protected XP3`), if any.
    #[serde(default)]
    encryption: Option<String>,
    strings: usize,
    translated: usize,
    /// Per-project overrides. `None` means "use the app default".
    #[serde(default)]
    source_lang: Option<String>,
    #[serde(default)]
    target_lang: Option<String>,
    /// Tone/style preset; `None` means use the app default.
    #[serde(default)]
    style: Option<String>,
    /// Also translate hardcoded strings in `js/plugins/**/*.js`.
    #[serde(default)]
    translate_plugins: bool,
    /// TyranoScript: replace scenario text directly instead of using the
    /// built-in `data/others/lang/mima.json` language pack.
    #[serde(default)]
    force_tyrano_replace: bool,
}

/// Where per-project cache files (strings, glossary, backups) live.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum CacheLocation {
    /// ~/.config/Mima/cache/projects/<id>
    #[default]
    Config,
    /// <game root>/.mima
    Project,
}

impl CacheLocation {
    fn as_str(self) -> &'static str {
        match self {
            CacheLocation::Config => "config",
            CacheLocation::Project => "project",
        }
    }

    fn from_str(value: &str) -> Self {
        if value.eq_ignore_ascii_case("project") {
            CacheLocation::Project
        } else {
            CacheLocation::Config
        }
    }

    fn other(self) -> Self {
        match self {
            CacheLocation::Config => CacheLocation::Project,
            CacheLocation::Project => CacheLocation::Config,
        }
    }
}

/// In-progress New Project form.
struct NewProjectDraft {
    name: String,
    name_edit: LineEditState,
    path: Option<PathBuf>,
    source_lang: String,
    target_lang: String,
    style: String,
    name_focus: gpui::FocusHandle,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum ProjectSettingsTab {
    #[default]
    General,
    Translation,
    Applied,
}

/// In-progress per-project settings.
struct ProjectSettingsDraft {
    id: String,
    name: String,
    name_edit: LineEditState,
    source_override: Option<String>,
    target_override: Option<String>,
    style_override: Option<String>,
    translate_plugins: bool,
    force_tyrano_replace: bool,
    tab: ProjectSettingsTab,
    name_focus: Option<gpui::FocusHandle>,
}

/// Persisted application settings (~/.config/Mima/settings.json).
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
struct Settings {
    /// Active AI backend: Ollama, OpenCode or Claude. Only one is used at a time.
    provider: AiProvider,
    /// Base URL without port, e.g. "http://127.0.0.1".
    ollama_host: String,
    /// Ollama API port.
    ollama_port: u16,
    /// Ollama model used for translation.
    model: String,
    /// OpenCode server URL. Empty = auto-discover the local OpenCode service.
    opencode_url: String,
    /// OpenCode server password. Empty = read from the local service file.
    opencode_password: String,
    /// OpenCode model in `providerID/modelID` form.
    opencode_model: String,
    /// Claude / Anthropic API base URL (default https://api.anthropic.com).
    claude_url: String,
    /// Claude API key (`x-api-key`).
    claude_api_key: String,
    /// Claude model id.
    claude_model: String,
    /// Source language of the game text.
    source_lang: String,
    /// Target language for translations.
    target_lang: String,
    /// Ask the model to reason before answering (default off).
    think: bool,
    /// UI theme: light | dark | dracula | custom.
    theme: String,
    /// Strings per Ollama request.
    batch_size: usize,
    /// Local port for the embedded MCP server.
    mcp_port: u16,
    /// Per-project cache location: "config" or "project".
    cache_location: String,
    /// Default tone/style preset for projects without an override.
    style: String,
    /// Wrap translated dialogue to the message window width.
    wrap_dialogue: bool,
    /// Default Wine/Proton prefix path for launching games.
    games_prefix: String,
    /// Keep local-only analytics history in `~/.config/Mima/analytics.jsonl`.
    analytics_enabled: bool,
}

impl Settings {
    fn url(&self) -> String {
        format!("{}:{}", self.ollama_host, self.ollama_port)
    }

    fn active_model(&self) -> &str {
        match self.provider {
            AiProvider::Ollama => &self.model,
            AiProvider::OpenCode => &self.opencode_model,
            AiProvider::Claude => &self.claude_model,
        }
    }

    fn set_active_model(&mut self, model: String) {
        match self.provider {
            AiProvider::Ollama => self.model = model,
            AiProvider::OpenCode => self.opencode_model = model,
            AiProvider::Claude => self.claude_model = model,
        }
    }

    fn provider_config(&self) -> ProviderConfig {
        self.provider_config_with_model(self.active_model())
    }

    fn provider_config_with_model(&self, model: &str) -> ProviderConfig {
        match self.provider {
            AiProvider::Ollama => ProviderConfig::ollama(self.url(), model),
            AiProvider::OpenCode => ProviderConfig::opencode(
                self.opencode_url.clone(),
                self.opencode_password.clone(),
                model,
            ),
            AiProvider::Claude => ProviderConfig::claude(
                self.claude_url.clone(),
                self.claude_api_key.clone(),
                model,
            ),
        }
    }

    fn cache_target(&self) -> CacheLocation {
        CacheLocation::from_str(&self.cache_location)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: AiProvider::Ollama,
            ollama_host: "http://127.0.0.1".into(),
            ollama_port: 11434,
            model: "gemma4:12b".into(),
            opencode_url: String::new(),
            opencode_password: String::new(),
            opencode_model: String::new(),
            claude_url: "https://api.anthropic.com".into(),
            claude_api_key: String::new(),
            claude_model: String::new(),
            source_lang: "Japanese".into(),
            target_lang: "English".into(),
            think: false,
            theme: "light".into(),
            batch_size: 15,
            mcp_port: DEFAULT_MCP_PORT,
            cache_location: "config".into(),
            style: "default".into(),
            wrap_dialogue: true,
            games_prefix: "~/Games/Prefix/Mima/default".into(),
            analytics_enabled: true,
        }
    }
}

/// Default save file opened in the Save Editor while the feature is being
/// debugged. A file picker can still load any other supported save.
const DEFAULT_SAVE_PATH: &str = "/home/lynnux/Games/Prefix/Unity/drive_c/users/steamuser/AppData/LocalLow/DefaultCompany/Haramase!semen transport project/SaveData/savedata1.json";

/// Which top-level page the app is on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum NavPage {
    Projects,
    SaveEditor,
    Cheats,
    Analytics,
    Settings,
    Glossary,
}

/// Selected section inside the Settings page.
#[derive(Clone, Copy, PartialEq, Debug)]
enum SettingsTab {
    Ai,
    Translation,
    Appearance,
    Storage,
    Games,
    Checks,
    Mcp,
}

/// State of the Ollama model-list fetch on the settings page.
#[derive(Clone, Debug, Default)]
enum ModelsStatus {
    #[default]
    NotLoaded,
    Loading,
    Loaded,
    Error(String),
}

/// State of the embedded MCP server.
#[derive(Clone, Debug)]
enum McpStatus {
    Listening,
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenFilter {
    Both,
    Input,
    Output,
}

/// A transient notification shown at the top of the window.
#[derive(Clone, Copy, PartialEq)]
enum ToastKind {
    Error,
    Info,
}

#[derive(Clone)]
struct Toast {
    message: String,
    kind: ToastKind,
    id: u64,
}

/// In-progress inline edit of one string's translation.
struct EditState {
    idx: usize,
    buffer: String,
    /// Cursor position in chars.
    cursor: usize,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// Selection anchor (char index); selection spans anchor..cursor.
    anchor: Option<usize>,
    /// Mouse drag in progress.
    dragging: bool,
}

/// One editable row in the Save Editor (a JSON save value).
struct SaveRowState {
    entry: mima_core::SaveEntry,
    /// Editable text for int/float/string rows.
    text: String,
    /// Caret/selection/undo state for the value field.
    edit: LineEditState,
    /// Current toggle state for bool rows.
    bool_value: bool,
    /// Edited since load/last save.
    dirty: bool,
    focus: gpui::FocusHandle,
}

/// Type filter for the Save Editor list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveKindFilter {
    All,
    Bool,
    Int,
    Float,
    Str,
}

