//! Mima — local game translation, possessed.
//! Light theme per UI.md. Two views: Projects dashboard (cards) when no
//! game is open, Translation editor (sidebar + table) when one is loaded.

use gpui::{
    AnimationExt as _, App, AppContext as _, Application, Bounds, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, WindowOptions, px, rgb, size,
};
use mima_core::glossary::{load_glossary, relevant_entries, save_glossary, Glossary, GlossaryEntry};
use mima_core::images::{ImageAsset, ImageMaskRegion, ImagePreviewInfo, ImageRecord};
use mima_core::ocr::{region_covered_by_mask, ImageTextRegion};
use mima_core::{
    cache_fresh, cache_fresh_kirikiri, cache_fresh_renpy, cache_key, detect_engine,
    extract_kirikiri, extract_renpy,
    extract_rpgm_opts, group_by_file, load_cache, merge_previous, ollama_tags, save_cache,
    translate_batch, ExtractOptions, TranslateItem, EngineId,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

// ─── Light Theme ──────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Theme {
    canvas: u32,
    surface: u32,
    surface_alt: u32,
    border: u32,
    border_soft: u32,
    text_primary: u32,
    text_secondary: u32,
    text_faint: u32,
    accent: u32,
    cta: u32,
    cta_text: u32,
    cta_hover: u32,
    green: u32,
    red: u32,
    yellow: u32,
}

const THEME_LIGHT: Theme = Theme {
    canvas: 0xFAFAFC,
    surface: 0xFFFFFF,
    surface_alt: 0xF3F4F6,
    border: 0xE5E7EB,
    border_soft: 0xEAECEF,
    text_primary: 0x111827,
    text_secondary: 0x6B7280,
    text_faint: 0x9CA3AF,
    accent: 0x2563EB,
    cta: 0x18181B,
    cta_text: 0xFFFFFF,
    cta_hover: 0x27272A,
    green: 0x22C55E,
    red: 0xDC2626,
    yellow: 0xF59E0B,
};

const THEME_DARK: Theme = Theme {
    canvas: 0x0F0F10,
    surface: 0x18181B,
    surface_alt: 0x27272A,
    border: 0x2E2E33,
    border_soft: 0x242429,
    text_primary: 0xF4F4F5,
    text_secondary: 0xA1A1AA,
    text_faint: 0x71717A,
    accent: 0x3B82F6,
    cta: 0x3B82F6,
    cta_text: 0xFFFFFF,
    cta_hover: 0x2563EB,
    green: 0x22C55E,
    red: 0xEF4444,
    yellow: 0xF59E0B,
};

const THEME_DRACULA: Theme = Theme {
    canvas: 0x282A36,
    surface: 0x21222C,
    surface_alt: 0x44475A,
    border: 0x44475A,
    border_soft: 0x383A46,
    text_primary: 0xF8F8F2,
    text_secondary: 0xBFC7D5,
    text_faint: 0x6272A4,
    accent: 0xBD93F9,
    cta: 0xBD93F9,
    cta_text: 0x282A36,
    cta_hover: 0xA97FE0,
    green: 0x50FA7B,
    red: 0xFF5555,
    yellow: 0xF1FA8C,
};

static THEME: std::sync::RwLock<Theme> = std::sync::RwLock::new(THEME_LIGHT);

fn theme() -> Theme {
    *THEME.read().unwrap_or_else(|e| e.into_inner())
}

macro_rules! theme_colors {
    ($($name:ident),* $(,)?) => {
        $(fn $name() -> u32 { theme().$name })*
    };
}

theme_colors!(
    canvas,
    surface,
    surface_alt,
    border,
    border_soft,
    text_primary,
    text_secondary,
    text_faint,
    accent,
    cta,
    cta_text,
    cta_hover,
    green,
    red,
    yellow,
);

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct ThemeFile {
    canvas: String,
    surface: String,
    surface_alt: String,
    border: String,
    border_soft: String,
    text_primary: String,
    text_secondary: String,
    text_faint: String,
    accent: String,
    cta: String,
    cta_text: String,
    cta_hover: String,
    green: String,
    red: String,
    yellow: String,
}

impl Default for ThemeFile {
    fn default() -> Self {
        Self {
            canvas: "#FAFAFC".into(),
            surface: "#FFFFFF".into(),
            surface_alt: "#F3F4F6".into(),
            border: "#E5E7EB".into(),
            border_soft: "#EAECEF".into(),
            text_primary: "#111827".into(),
            text_secondary: "#6B7280".into(),
            text_faint: "#9CA3AF".into(),
            accent: "#2563EB".into(),
            cta: "#18181B".into(),
            cta_text: "#FFFFFF".into(),
            cta_hover: "#27272A".into(),
            green: "#22C55E".into(),
            red: "#DC2626".into(),
            yellow: "#F59E0B".into(),
        }
    }
}

/// Path with the home directory abbreviated to `~`.
fn short_path(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if let Ok(home) = std::env::var("HOME") {
        if let Some(rest) = s.strip_prefix(&home) {
            return format!("~{rest}");
        }
    }
    s
}

fn custom_theme_path() -> Option<PathBuf> {
    Some(config_dir()?.join("custom.theme"))
}

fn ensure_custom_theme_file() {
    if let Some(path) = custom_theme_path() {
        if !path.exists() {
            if let Ok(json) = serde_json::to_string_pretty(&ThemeFile::default()) {
                let _ = std::fs::write(&path, json);
            }
        }
    }
}

fn hex_color(s: &str) -> u32 {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16).unwrap_or(0)
}

fn load_custom_theme() -> Theme {
    let Some(path) = custom_theme_path() else {
        return THEME_LIGHT;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return THEME_LIGHT;
    };
    let Ok(f) = serde_json::from_str::<ThemeFile>(&text) else {
        return THEME_LIGHT;
    };
    Theme {
        canvas: hex_color(&f.canvas),
        surface: hex_color(&f.surface),
        surface_alt: hex_color(&f.surface_alt),
        border: hex_color(&f.border),
        border_soft: hex_color(&f.border_soft),
        text_primary: hex_color(&f.text_primary),
        text_secondary: hex_color(&f.text_secondary),
        text_faint: hex_color(&f.text_faint),
        accent: hex_color(&f.accent),
        cta: hex_color(&f.cta),
        cta_text: hex_color(&f.cta_text),
        cta_hover: hex_color(&f.cta_hover),
        green: hex_color(&f.green),
        red: hex_color(&f.red),
        yellow: hex_color(&f.yellow),
    }
}

fn apply_theme(name: &str) {
    let t = match name {
        "dark" => THEME_DARK,
        "dracula" => THEME_DRACULA,
        "custom" => load_custom_theme(),
        _ => THEME_LIGHT,
    };
    *THEME.write().unwrap_or_else(|e| e.into_inner()) = t;
}

/// Font that covers Latin + CJK. GPUI's default font has no Japanese glyphs,
/// and per-glyph fallback is extremely slow (and can hang the text layout).
const UI_FONT: &str = "Noto Sans CJK JP";

/// True when text contains CJK characters and needs the CJK font.
fn needs_cjk_font(s: &str) -> bool {
    s.chars().any(|c| {
        let o = c as u32;
        (0x2E80..=0x9FFF).contains(&o)
            || (0xAC00..=0xD7AF).contains(&o)
            || (0xF900..=0xFAFF).contains(&o)
            || (0xFE30..=0xFE4F).contains(&o)
            || (0xFF00..=0xFFEF).contains(&o)
    })
}

/// Frame cadence probe (MIMA_PROFILE=1): logs per-frame interval and
/// row-build time percentiles so scrolling stutter is measurable.
fn prof_frame_tick() {
    use std::sync::{Mutex, OnceLock};
    type Probe = (std::time::Instant, Vec<u128>);
    static PROBE: OnceLock<Mutex<Probe>> = OnceLock::new();
    let m = PROBE.get_or_init(|| Mutex::new((std::time::Instant::now(), Vec::new())));
    let Ok(mut g) = m.lock() else { return };
    let now = std::time::Instant::now();
    let dt = now.duration_since(g.0).as_millis();
    g.0 = now;
    g.1.push(dt);
    if g.1.len() >= 120 {
        let mut v = std::mem::take(&mut g.1);
        v.sort_unstable();
        let q = |f: f64| v[((v.len() as f64 * f) as usize).min(v.len() - 1)];
        eprintln!(
            "[prof] frames={} interval p50={}ms p90={}ms p99={}ms max={}ms",
            v.len(),
            q(0.5),
            q(0.9),
            q(0.99),
            v[v.len() - 1]
        );
    }
}

fn prof_frame_done(t0: std::time::Instant) {
    use std::sync::{Mutex, OnceLock};
    static PROBE: OnceLock<Mutex<(u128, usize)>> = OnceLock::new();
    let m = PROBE.get_or_init(|| Mutex::new((0, 0)));
    let Ok(mut g) = m.lock() else { return };
    let us = t0.elapsed().as_micros();
    g.0 += us;
    g.1 += 1;
    if g.1 >= 120 {
        eprintln!("[prof] build avg={}us", g.0 / g.1 as u128);
        *g = (0, 0);
    }
}

/// Single-pass clip for table cells: cap at 120 chars and render
/// newlines as a visible marker without allocating the whole string.
fn clip_row_text(text: &str, nl_repl: &str) -> String {
    const LIMIT: usize = 120;
    let mut out = String::with_capacity(160);
    let mut n = 0;
    for ch in text.chars() {
        let next = if ch == '\n' { nl_repl.chars().count() } else { 1 };
        if n + next > LIMIT {
            out.push('…');
            break;
        }
        if ch == '\n' {
            out.push_str(nl_repl);
        } else {
            out.push(ch);
        }
        n += next;
    }
    out
}

/// (line index, column, line start) for a char-index cursor.
fn cursor_line_col(chars: &[char], cursor: usize) -> (usize, usize, usize) {
    let mut line = 0usize;
    let mut start = 0usize;
    for (i, c) in chars.iter().enumerate().take(cursor) {
        if *c == '\n' {
            line += 1;
            start = i + 1;
        }
    }
    (line, cursor.saturating_sub(start), start)
}

fn line_start_end(chars: &[char], line: usize) -> (usize, usize) {
    let mut current = 0usize;
    let mut start = 0usize;
    for (i, c) in chars.iter().enumerate() {
        if current == line {
            if *c == '\n' {
                return (start, i);
            }
        } else if *c == '\n' {
            current += 1;
            start = i + 1;
        }
    }
    (start, chars.len())
}

fn word_left(chars: &[char], mut cursor: usize) -> usize {
    while cursor > 0 && chars[cursor - 1].is_whitespace() {
        cursor -= 1;
    }
    while cursor > 0 && !chars[cursor - 1].is_whitespace() {
        cursor -= 1;
    }
    cursor
}

fn word_right(chars: &[char], mut cursor: usize) -> usize {
    while cursor < chars.len() && chars[cursor].is_whitespace() {
        cursor += 1;
    }
    while cursor < chars.len() && !chars[cursor].is_whitespace() {
        cursor += 1;
    }
    cursor
}

/// Human-readable duration, e.g. "1m 05s".
fn fmt_secs(s: u64) -> String {
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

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

/// A remembered project on the dashboard. Persisted to ~/.config/Lynnux/Mima/projects.json.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct ProjectEntry {
    /// Stable project id (CUID-like). Owns the project's cache folder.
    #[serde(default)]
    id: String,
    name: String,
    path: String,
    engine: String,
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
    /// Also translate hardcoded strings in `js/plugins/*.js`.
    #[serde(default)]
    translate_plugins: bool,
}

/// Where per-project cache files (strings, glossary, backups) live.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum CacheLocation {
    /// ~/.config/Lynnux/Mima/cache/projects/<id>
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
    source_override: Option<String>,
    target_override: Option<String>,
    style_override: Option<String>,
    translate_plugins: bool,
    tab: ProjectSettingsTab,
    name_focus: Option<gpui::FocusHandle>,
}

/// Persisted application settings (~/.config/Lynnux/Mima/settings.json).
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
struct Settings {
    /// Base URL without port, e.g. "http://127.0.0.1".
    ollama_host: String,
    /// Ollama API port.
    ollama_port: u16,
    /// Ollama model used for translation.
    model: String,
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
}

impl Settings {
    fn url(&self) -> String {
        format!("{}:{}", self.ollama_host, self.ollama_port)
    }

    fn cache_target(&self) -> CacheLocation {
        CacheLocation::from_str(&self.cache_location)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ollama_host: "http://127.0.0.1".into(),
            ollama_port: 11434,
            model: "gemma4:12b".into(),
            source_lang: "Japanese".into(),
            target_lang: "English".into(),
            think: false,
            theme: "light".into(),
            batch_size: 15,
            mcp_port: DEFAULT_MCP_PORT,
            cache_location: "config".into(),
            style: "default".into(),
            wrap_dialogue: true,
        }
    }
}

/// Which top-level page the app is on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum NavPage {
    Projects,
    SaveEditor,
    Cheats,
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

impl EditState {
    fn new(idx: usize, buffer: String, cursor: usize) -> Self {
        Self {
            idx,
            buffer,
            cursor,
            undo: Vec::new(),
            redo: Vec::new(),
            anchor: None,
            dragging: false,
        }
    }
}

/// Ordered selection range (start, end) in char indices, if any.
fn selection_range(edit: &EditState) -> Option<(usize, usize)> {
    let anchor = edit.anchor?;
    if anchor == edit.cursor {
        None
    } else {
        Some((anchor.min(edit.cursor), anchor.max(edit.cursor)))
    }
}

/// Map a window position to a char index in the editor buffer.
fn editor_index_for_pos(
    w: &mut gpui::Window,
    bounds: gpui::Bounds<gpui::Pixels>,
    lines: &[String],
    font_family: &'static str,
    position: gpui::Point<gpui::Pixels>,
    line_h: f32,
) -> usize {
    let local = position - bounds.origin;
    let line = ((f32::from(local.y) / line_h).floor().max(0.0) as usize)
        .min(lines.len().saturating_sub(1));
    let text = &lines[line];
    let font_size = px(14.);
    let font = gpui::font(font_family);
    let color = gpui::Hsla::from(rgb(text_primary()));
    let runs = [gpui::TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let layout = w
        .text_system()
        .layout_line(text, font_size, &runs, None);
    let mut byte = layout.closest_index_for_x(local.x);
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    let col = text[..byte].chars().count();
    let mut line_start_char = 0usize;
    for l in lines.iter().take(line) {
        line_start_char += l.chars().count() + 1;
    }
    line_start_char + col
}

/// What a context menu was opened on.
#[derive(Clone, Debug)]
enum MenuTarget {
    String(usize),
    StringRange(usize, usize),
    File(String),
    Project(usize),
    TranslateButton,
    ImageArea {
        rel: String,
        include: bool,
        index: usize,
    },
}

/// Which virtualized list a scrollbar drag controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollTarget {
    Table,
    Files,
    Images,
}

/// Top section of the project editor sidebar: translatable strings or image
/// assets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectTab {
    Strings,
    Images,
}

#[derive(Clone)]
struct ImageFileNode {
    name: String,
    size: u64,
}

#[derive(Clone, Default)]
struct ImageDirNode {
    dirs: BTreeMap<String, ImageDirNode>,
    files: Vec<ImageFileNode>,
    count: usize,
}

/// One visible row of the flattened image tree sidebar.
#[derive(Clone)]
struct ImageTreeRow {
    path: String,
    name: String,
    depth: usize,
    is_dir: bool,
    size: u64,
    count: usize,
}

#[derive(Clone)]
struct ImagePreviewState {
    rel_path: String,
    state: ImagePreviewStatus,
}

#[derive(Clone)]
enum ImagePreviewStatus {
    Loading,
    Ready(ImagePreviewInfo),
    Error(String),
}

/// In-progress drag to redraw a detected image-text box. Coordinates are
/// normalized 0..1000 relative to the image.
#[derive(Clone, Copy)]
struct ImageBoxDrag {
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
}

/// In-progress pan drag of a zoomed image preview.
#[derive(Clone, Copy)]
struct ImagePanDrag {
    start_x: f32,
    start_y: f32,
    start_pan_x: f32,
    start_pan_y: f32,
}

/// What dragging on the image preview does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageTool {
    Box,
    Include,
    Exclude,
}

/// Inline modal state for renaming a check/hide area.
struct AreaRenameState {
    rel_path: String,
    include: bool,
    index: usize,
    value: String,
    focus: gpui::FocusHandle,
}

/// Modal state for editing a text region's font/color overrides.
struct TextStyleEditState {
    rel_path: String,
    index: usize,
    fonts: Vec<String>,
    font: Option<String>,
    fill: String,
    outline: String,
    /// Rotation text as typed/displayed, in degrees (-180..180).
    rotation: String,
    /// True while rotation is still automatic (AI hint or 0).
    rotation_auto: bool,
    active_field: usize,
    focus: gpui::FocusHandle,
}

fn format_rotation_degrees(value: f32) -> String {
    let v = if value.is_finite() {
        value.clamp(-180.0, 180.0)
    } else {
        0.0
    };
    let v = if v.abs() < 0.05 { 0.0 } else { v };
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v)
    } else {
        let s = format!("{:.1}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn rotation_from_slider_x(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    let frac = ((x - left) / width).clamp(0.0, 1.0);
    (frac * 360.0 - 180.0).round()
}

fn build_image_tree(assets: &[ImageAsset]) -> ImageDirNode {
    let mut root = ImageDirNode::default();
    for asset in assets {
        let parts: Vec<&str> = asset
            .rel_path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut node = &mut root;
        for (i, part) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                node.files.push(ImageFileNode {
                    name: (*part).to_string(),
                    size: asset.size,
                });
            } else {
                node = node.dirs.entry((*part).to_string()).or_default();
            }
        }
    }
    sort_and_count_image_tree(&mut root);
    root
}

fn sort_and_count_image_tree(node: &mut ImageDirNode) -> usize {
    node.files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut count = node.files.len();
    for child in node.dirs.values_mut() {
        count += sort_and_count_image_tree(child);
    }
    node.count = count;
    count
}

fn flatten_image_tree(
    node: &ImageDirNode,
    prefix: &str,
    depth: usize,
    expanded: &HashSet<String>,
    out: &mut Vec<ImageTreeRow>,
) {
    for (name, child) in &node.dirs {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        out.push(ImageTreeRow {
            path: path.clone(),
            name: name.clone(),
            depth,
            is_dir: true,
            size: 0,
            count: child.count,
        });
        if expanded.contains(&path) {
            flatten_image_tree(child, &path, depth + 1, expanded, out);
        }
    }
    for file in &node.files {
        let path = if prefix.is_empty() {
            file.name.clone()
        } else {
            format!("{prefix}/{}", file.name)
        };
        out.push(ImageTreeRow {
            path,
            name: file.name.clone(),
            depth,
            is_dir: false,
            size: file.size,
            count: 0,
        });
    }
}

/// Show `foo.png_` as `foo.png`; the trailing underscore is only the engine's
/// encrypted-asset marker.
fn display_image_name(name: &str) -> String {
    if let Some(stripped) = name.strip_suffix('_') {
        let lower = stripped.to_lowercase();
        if [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            return stripped.to_string();
        }
    }
    name.to_string()
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn image_info_badge(text: String) -> gpui::Div {
    gpui::div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(surface_alt()))
        .text_xs()
        .text_color(rgb(text_secondary()))
        .child(text)
}

fn image_empty_state(icon: &str, title: &str, subtitle: &str) -> gpui::Div {
    let mut col = gpui::div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .child(gpui::div().text_2xl().child(icon.to_string()))
        .child(
            gpui::div()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(text_secondary()))
                .child(title.to_string()),
        );
    if !subtitle.is_empty() {
        col = col.child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .cjk_font_for(subtitle)
                .child(subtitle.to_string()),
        );
    }
    col
}

/// In-flight scrollbar drag (thumb or track click).
#[derive(Clone, Copy)]
struct ScrollDrag {
    target: ScrollTarget,
    /// Pointer y (window coords) when the drag started.
    start_y: f32,
    /// Scroll position (px from top, positive) when the drag started.
    start_pos: f32,
    /// Maximum scroll position.
    max: f32,
    /// Available thumb travel in px (track length - thumb length).
    travel: f32,
}

#[derive(Clone)]
struct ContextMenuState {
    target: MenuTarget,
    x: f32,
    y: f32,
    /// "Translate with model" submenu opened (hover or click).
    submenu_open: bool,
}

/// Snapshot of an MCP-started translation job, shown in the editor header.
#[derive(Clone, Default)]
struct McpJobView {
    project_id: String,
    status: String,
    processed: usize,
    total: usize,
    failed: usize,
    current_file: Option<String>,
}

impl McpJobView {
    fn from_status(value: &serde_json::Value) -> Option<Self> {
        let status = value.get("status").and_then(|v| v.as_str())?;
        if !matches!(status, "starting" | "running" | "cancelling") {
            return None;
        }
        let num = |key: &str| {
            value
                .get(key)
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize
        };
        Some(Self {
            project_id: value
                .get("project")
                .and_then(|p| p.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            status: status.to_string(),
            processed: num("processed"),
            total: num("total"),
            failed: num("failed"),
            current_file: value
                .get("current_file")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        })
    }

    fn text(&self) -> String {
        if self.status == "cancelling" {
            return format!(
                "MCP: cancelling — {}/{}",
                self.processed, self.total
            );
        }
        let mut text = if self.total > 0 {
            format!("MCP: {}/{}", self.processed, self.total)
        } else {
            "MCP: translating…".to_string()
        };
        if let Some(file) = &self.current_file {
            text.push_str(" · ");
            text.push_str(file);
        }
        if self.failed > 0 {
            text.push_str(&format!(" · {} failed", self.failed));
        }
        text
    }
}

struct AppState {
    game_path: Option<String>,
    engine_label: String,
    engine_id: EngineId,
    table: Option<mima_core::StringTable>,
    groups: HashMap<String, Vec<usize>>,
    selected_file: Option<String>,
    selected_string: Option<usize>,
    ai_running: bool,
    ai_done: usize,
    ai_total: usize,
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
    settings: Settings,
    models: Vec<String>,
    models_status: ModelsStatus,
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
    area_rename: Option<AreaRenameState>,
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
    image_box_drag: Option<ImageBoxDrag>,
}

impl AppState {
    fn new(cx: &mut gpui::Context<Self>) -> Self {
        ensure_prompt_files();
        ensure_custom_theme_file();
        let settings = load_settings();
        apply_theme(&settings.theme);
        let (mcp_status, mcp_server) = start_mcp_server(settings.mcp_port);
        Self {
            game_path: None,
            engine_label: "No game loaded".into(),
            engine_id: EngineId::Unsupported,
            table: None,
            groups: HashMap::new(),
            selected_file: None,
            selected_string: None,
            ai_running: false,
            ai_done: 0,
            ai_total: 0,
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
            settings,
            models: Vec::new(),
            models_status: ModelsStatus::default(),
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
            area_rename: None,
            text_style_edit: None,
            rotation_slider_dragging: false,
            rotation_track_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_stage_size: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_stage_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            image_frame_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            selected_ocr_item: None,
            image_box_drag: None,
        }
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
                        }
                        draft.path = Some(path);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn create_new_project(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.new_project_dialog.as_ref() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.toast(ToastKind::Error, "Give the project a name", cx);
            return;
        }
        let Some(path) = draft.path.clone() else {
            self.toast(ToastKind::Error, "Choose the game folder", cx);
            return;
        };
        let root = resolve_game_root(&path);
        let engine_id = detect_engine(&root);
        if engine_id == EngineId::Unsupported {
            self.toast(
                ToastKind::Error,
                "No supported game found in that folder (RPG Maker MV/MZ, KiriKiri or Ren'Py)",
                cx,
            );
            return;
        }

        let path_str = root.to_string_lossy().into_owned();
        let engine = engine_id.label().to_string();
        let source = draft.source_lang.clone();
        let target = draft.target_lang.clone();
        let style = if draft.style == "default" {
            None
        } else {
            Some(draft.style.clone())
        };

        match self.projects.iter_mut().find(|p| p.path == path_str) {
            Some(existing) => {
                existing.name = name;
                existing.engine = engine;
                existing.source_lang = Some(source);
                existing.target_lang = Some(target);
                existing.style = style;
            }
            None => self.projects.push(ProjectEntry {
                id: new_project_id(),
                name,
                path: path_str,
                engine,
                strings: 0,
                translated: 0,
                source_lang: Some(source),
                target_lang: Some(target),
                style,
                translate_plugins: false,
            }),
        }
        save_projects(&self.projects);
        self.new_project_dialog = None;
        self.open_path(root, cx);
        cx.notify();
    }

    fn sim_new_project(&mut self, cx: &mut gpui::Context<Self>) {
        self.new_project_dialog = Some(NewProjectDraft {
            name: "Modal Test".into(),
            path: Some(PathBuf::from("/tmp/opencode/fakegame3")),
            source_lang: self.settings.source_lang.clone(),
            target_lang: self.settings.target_lang.clone(),
            style: "default".into(),
            name_focus: cx.focus_handle(),
        });
        cx.notify();
    }

    fn sim_project_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let entry = self
            .current_project_entry()
            .cloned()
            .or_else(|| self.projects.first().cloned());
        let Some(entry) = entry else {
            return;
        };
        self.project_settings = Some(ProjectSettingsDraft {
            id: entry.id,
            name: entry.name,
            source_override: entry.source_lang,
            target_override: entry.target_lang,
            style_override: entry.style,
            translate_plugins: entry.translate_plugins,
            tab: ProjectSettingsTab::General,
            name_focus: Some(cx.focus_handle()),
        });
        cx.notify();
    }

    fn sim_create_project(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        self.new_project_dialog = Some(NewProjectDraft {
            name: "Sim Project".into(),
            path: Some(path),
            source_lang: "Japanese".into(),
            target_lang: "English".into(),
            style: "natural".into(),
            name_focus: cx.focus_handle(),
        });
        self.create_new_project(cx);
    }

    /// CLI-arg path: same background load, skipping the dialog.
    fn open_path(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                load_path(this, &mut cx, path).await;
            }
        })
        .detach();
    }

    fn log(&mut self, msg: impl Into<String>) {
        self.log_line = msg.into();
    }

    /// Upsert the currently loaded game into the remembered-projects list
    /// (keeping its id) and persist it to disk.
    fn record_project(&mut self) {
        let Some(path) = self.game_path.clone() else { return };
        let Some(table) = self.table.as_ref() else { return };
        let translated = table
            .strings
            .iter()
            .filter(|s| !s.translation.as_deref().unwrap_or("").is_empty())
            .count();
        let name = std::path::Path::new(&path)
            .parent()
            .and_then(|pp| pp.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Project".into());

        match self.projects.iter_mut().find(|e| e.path == path) {
            Some(existing) => {
                if existing.name.trim().is_empty() {
                    existing.name = name;
                }
                existing.engine = self.engine_label.clone();
                existing.strings = table.strings.len();
                existing.translated = translated;
            }
            None => self.projects.push(ProjectEntry {
                id: new_project_id(),
                name,
                path,
                engine: self.engine_label.clone(),
                strings: table.strings.len(),
                translated,
                source_lang: None,
                target_lang: None,
                style: None,
                translate_plugins: false,
            }),
        }
        save_projects(&self.projects);
    }

    /// Nav pill click: switch page (Projects toggles dashboard/editor).
    fn go_to(&mut self, page: NavPage, cx: &mut gpui::Context<Self>) {
        if page == NavPage::Projects
            && self.active_nav == NavPage::Projects
            && self.table.is_some()
        {
            self.show_projects = !self.show_projects;
        } else {
            self.active_nav = page;
            if page == NavPage::Settings && matches!(self.models_status, ModelsStatus::NotLoaded)
            {
                self.fetch_models(cx);
            }
        }
    }

    /// Change the Ollama port, persist it, and re-test the connection.
    fn set_port(&mut self, port: u16, cx: &mut gpui::Context<Self>) {
        if self.settings.ollama_port == port {
            return;
        }
        self.settings.ollama_port = port;
        save_settings(&self.settings);
        self.fetch_models(cx);
    }

    /// Repaint when the user scrolls (scrollbars are drawn by the view, but
    /// scrolling the list does not notify it by itself).
    fn start_scroll_watch(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut last = (0.0f32, 0.0f32, 0.0f32);
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    let cur = this
                        .read_with(&cx, |state: &AppState, _| {
                            let a: f32 =
                                (-state.table_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            let b: f32 =
                                (-state.files_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            let c: f32 =
                                (-state.image_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            (a, b, c)
                        })
                        .unwrap_or((0.0, 0.0, 0.0));
                    if (cur.0 - last.0).abs() > 0.5
                        || (cur.1 - last.1).abs() > 0.5
                        || (cur.2 - last.2).abs() > 0.5
                    {
                        last = cur;
                        let _ = this.update(&mut cx, |_state: &mut Self, cx| {
                            cx.notify();
                        });
                    }
                }
            }
        })
        .detach();
    }

    /// Background poll of Ollama reachability (footer dot), every 10s.
    fn start_ollama_watch(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    let Ok(host) =
                        this.read_with(&cx, |state: &AppState, _| state.settings.url())
                    else {
                        break;
                    };
                    let tags = cx
                        .background_spawn(async move { ollama_tags(&host) })
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        let mut changed = false;
                        match tags {
                            Ok(names) => {
                                if state.ollama_ok != Some(true) {
                                    state.ollama_ok = Some(true);
                                    changed = true;
                                }
                                if state.models != names {
                                    state.models = names;
                                    state.models_status = ModelsStatus::Loaded;
                                    changed = true;
                                }
                            }
                            Err(e) => {
                                if state.ollama_ok != Some(false) {
                                    state.ollama_ok = Some(false);
                                    changed = true;
                                }
                                state.models_status = ModelsStatus::Error(e.to_string());
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(10))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Immediate one-shot Ollama check (footer badge click).
    fn check_ollama_once(&mut self, cx: &mut gpui::Context<Self>) {
        let host = self.settings.url();
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let ok = cx
                    .background_spawn(async move { ollama_tags(&host).is_ok() })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.ollama_ok = Some(ok);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Fetch installed model names from Ollama on a background thread.
    fn fetch_models(&mut self, cx: &mut gpui::Context<Self>) {
        self.models_status = ModelsStatus::Loading;
        let host = self.settings.url();

        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx.background_spawn(async move { ollama_tags(&host) }).await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(names) => {
                            state.models = names;
                            state.models_status = ModelsStatus::Loaded;
                            state.log("Ollama connection OK");
                        }
                        Err(e) => {
                            state.models = Vec::new();
                            state.models_status = ModelsStatus::Error(format!("{e}"));
                            state.log(format!("Ollama unreachable: {e}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Import glossary terms from a JSON file (our format, an XLibrary pack,
    /// or a bare array), merging them into the current project's glossary.
    fn import_glossary(&mut self, cx: &mut gpui::Context<Self>) {
        if self.current_project_id().is_none() {
            self.log("Open a project first");
            cx.notify();
            return;
        }

        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Import glossary")
            .add_filter("Glossary", &["json"])
            .pick_file();

        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(file) = dialog.await else { return };
                let path = file.path().to_path_buf();
                let loaded = cx
                    .background_spawn(async move { mima_core::glossary::load_glossary(&path) })
                    .await;

                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match loaded {
                        Ok(incoming) => {
                            let total = incoming.entries.len();
                            let added = mima_core::glossary::merge(
                                &mut state.glossary,
                                incoming.entries,
                            );
                            if let Some(id) = state.current_project_id() {
                                if let Some(gpath) = state.glossary_path(&id) {
                                    if let Err(e) = save_glossary(&gpath, &state.glossary) {
                                        state.log(format!("Glossary save failed: {e}"));
                                    } else {
                                        state.log(format!(
                                            "Glossary: {added} new terms ({total} in file)"
                                        ));
                                    }
                                }
                            }
                        }
                        Err(e) => state.log(format!("Glossary import failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Persist the current table into the project's strings cache.
    fn save_project_cache(&mut self) {
        let translate_plugins = self
            .current_project_entry()
            .map(|p| p.translate_plugins)
            .unwrap_or(false);
        if let Some(id) = self.current_project_id() {
            if let Some(cache) = self.cache_path(&id) {
                if let Some(table) = self.table.as_ref() {
                    if let Err(e) = save_cache(&cache, table, translate_plugins) {
                        eprintln!("[mima] cache save failed: {e}");
                    }
                }
                self.cache_mtime = std::fs::metadata(&cache)
                    .and_then(|m| m.modified())
                    .ok();
            }
        }
        self.save_images_cache();
    }

    /// Reload the current project's strings after the embedded MCP server
    /// translated some of them. Called from the UI tick when the cache mtime
    /// changed and no translation job holds the project lock.
    fn reload_cached_table(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(id) = self.current_project_id() else {
            return;
        };
        let Some(cache) = self.cache_path(&id) else {
            return;
        };
        let Ok(table) = load_cache(&cache) else {
            return;
        };
        let mtime = std::fs::metadata(&cache)
            .and_then(|m| m.modified())
            .ok();

        self.table = Some(table);
        if let Some(table) = &self.table {
            self.groups = group_by_file(&table.strings);
        }
        let mut files: Vec<String> = self.groups.keys().cloned().collect();
        files.sort();
        if self
            .selected_file
            .as_ref()
            .map(|f| !self.groups.contains_key(f))
            .unwrap_or(true)
        {
            self.selected_file = files.first().cloned();
        }
        if let Some(index) = self.selected_string {
            if self
                .table
                .as_ref()
                .map(|t| index >= t.strings.len())
                .unwrap_or(true)
            {
                self.selected_string = None;
            }
        }
        self.selected_range = None;
        self.selection_anchor = None;
        self.cache_mtime = mtime;
        self.run_search();
        self.record_project();
        self.log("Reloaded translations written by the MCP server");
        cx.notify();
    }

    /// The project id of the currently open game, if any.
    fn current_project_id(&self) -> Option<String> {
        let gp = self.game_path.as_ref()?;
        self.projects
            .iter()
            .find(|p| &p.path == gp)
            .map(|p| p.id.clone())
    }

    fn project_path_for_id(&self, id: &str) -> Option<String> {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.path.clone())
            .or_else(|| self.game_path.clone())
    }

    fn current_project_entry(&self) -> Option<&ProjectEntry> {
        let path = self.game_path.as_ref()?;
        self.projects.iter().find(|p| &p.path == path)
    }

    fn effective_source_lang(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.source_lang.clone())
            .unwrap_or_else(|| self.settings.source_lang.clone())
    }

    fn effective_target_lang(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.target_lang.clone())
            .unwrap_or_else(|| self.settings.target_lang.clone())
    }

    fn effective_style(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.style.clone())
            .unwrap_or_else(|| self.settings.style.clone())
    }

    fn cache_path(&self, id: &str) -> Option<PathBuf> {
        prepare_cache_path(
            id,
            self.project_path_for_id(id).as_deref(),
            self.settings.cache_target(),
        )
    }

    fn images_cache_path(&self, id: &str) -> Option<PathBuf> {
        self.cache_path(id).map(|path| path.with_file_name("Images.jsonl"))
    }

    /// Persist per-image OCR boxes and check/hide areas to `Images.jsonl`.
    fn save_images_cache(&self) {
        let Some(id) = self.current_project_id() else {
            return;
        };
        let Some(path) = self.images_cache_path(&id) else {
            return;
        };
        let mut keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        keys.extend(self.image_text.keys().cloned());
        keys.extend(self.image_include.keys().cloned());
        keys.extend(self.image_exclude.keys().cloned());
        let mut records: Vec<ImageRecord> = keys
            .into_iter()
            .filter_map(|key| {
                let texts = self.image_text.get(&key).cloned().unwrap_or_default();
                let include = self.image_include.get(&key).cloned().unwrap_or_default();
                let exclude = self.image_exclude.get(&key).cloned().unwrap_or_default();
                if texts.is_empty() && include.is_empty() && exclude.is_empty() {
                    None
                } else {
                    Some(ImageRecord {
                        key,
                        include,
                        exclude,
                        texts,
                    })
                }
            })
            .collect();
        if let Err(e) = mima_core::images::save_images_cache(&path, &mut records) {
            eprintln!("[mima] Images.jsonl save failed: {e}");
        }
    }

    fn glossary_path(&self, id: &str) -> Option<PathBuf> {
        prepare_glossary_path(
            id,
            self.project_path_for_id(id).as_deref(),
            self.settings.cache_target(),
        )
    }

    fn backup_dir(&self, id: &str) -> Option<PathBuf> {
        existing_backup_dir(
            id,
            self.project_path_for_id(id).as_deref(),
            self.settings.cache_target(),
        )
    }

    /// Switch per-project cache storage and migrate the open project now.
    fn set_cache_location(&mut self, location: CacheLocation, cx: &mut gpui::Context<Self>) {
        if self.settings.cache_target() == location {
            return;
        }
        if self.ai_running || self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "Wait for the translation job to finish before moving the cache",
                cx,
            );
            return;
        }
        self.settings.cache_location = location.as_str().to_string();
        save_settings(&self.settings);

        if let Some(id) = self.current_project_id() {
            if self.table.is_some() {
                self.save_project_cache();
            }
            if let Some(path) = self.glossary_path(&id) {
                let _ = save_glossary(&path, &self.glossary);
            }
            self.cache_mtime = self
                .cache_path(&id)
                .and_then(|path| std::fs::metadata(path).ok())
                .and_then(|meta| meta.modified().ok());
        }

        let label = match location {
            CacheLocation::Config => "app config",
            CacheLocation::Project => "project folder (.mima)",
        };
        self.toast(
            ToastKind::Info,
            format!("Cache location set to {label}"),
            cx,
        );
        cx.notify();
    }

    /// True when another process (the MCP server) is translating this project.
    fn external_translation_running(&self) -> bool {
        if self.translation_lock.is_some() {
            return false;
        }
        let Some(id) = self.current_project_id() else {
            return false;
        };
        let Some(cache) = self.cache_path(&id) else {
            return false;
        };
        mima_core::translation_lock_active(&cache)
    }

    /// True when the strings cache changed on disk since this app loaded or
    /// saved it (for example, an MCP job finished while an edit was open).
    fn cache_changed_on_disk(&self) -> bool {
        if self.translation_lock.is_some() {
            return false;
        }
        let Some(id) = self.current_project_id() else {
            return false;
        };
        let Some(cache) = self.cache_path(&id) else {
            return false;
        };
        if mima_core::translation_lock_active(&cache) {
            return false;
        }
        let mtime = std::fs::metadata(&cache)
            .and_then(|m| m.modified())
            .ok();
        match (mtime, self.cache_mtime) {
            (Some(now), Some(loaded)) => now != loaded,
            _ => false,
        }
    }

    /// Apply the in-progress inline edit (Enter / focus change), marking the
    /// string as human-edited and saving to disk.
    fn commit_edit(&mut self, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(edit) = self.editing.take() else { return };
        let Some(table) = self.table.as_mut() else { return };
        if edit.idx >= table.strings.len() {
            return;
        }
        let text = edit.buffer.trim_end().to_string();
        let s = &mut table.strings[edit.idx];
        if text.is_empty() {
            s.translation = None;
            s.origin = mima_core::model::Origin::None;
        } else {
            s.translation = Some(text);
            s.origin = mima_core::model::Origin::Edited;
        }
        s.problems.clear();
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove a translation (right-click → Discard).
    fn discard_translation(&mut self, idx: usize, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(table) = self.table.as_mut() else { return };
        if let Some(s) = table.strings.get_mut(idx) {
            s.translation = None;
            s.origin = mima_core::model::Origin::None;
            s.problems.clear();
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Copy the source text into the translation slot (useful for names that
    /// must not change).
    fn set_translation_to_source(&mut self, idx: usize, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(table) = self.table.as_mut() else { return };
        if let Some(s) = table.strings.get_mut(idx) {
            s.translation = Some(s.source.clone());
            s.origin = mima_core::model::Origin::Edited;
        }
        self.save_project_cache();
        self.record_project();
    }

    /// Discard translations for a range of string indices.
    fn discard_range(&mut self, a: usize, b: usize, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        if let Some(table) = self.table.as_mut() {
            for i in a..=b.min(table.strings.len().saturating_sub(1)) {
                if let Some(s) = table.strings.get_mut(i) {
                    s.translation = None;
                    s.origin = mima_core::model::Origin::None;
                    s.problems.clear();
                }
            }
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove every translation in one file section.
    fn discard_file_translations(&mut self, file: &str) {
        let Some(indices) = self.groups.get(file).cloned() else { return };
        if let Some(table) = self.table.as_mut() {
            for i in indices {
                if let Some(s) = table.strings.get_mut(i) {
                    s.translation = None;
                    s.origin = mima_core::model::Origin::None;
                    s.problems.clear();
                }
            }
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove a project from the dashboard, optionally deleting its cache.
    fn remove_project(&mut self, index: usize, delete_cache: bool) {
        if index >= self.projects.len() {
            return;
        }
        let entry = self.projects.remove(index);
        if delete_cache {
            if let Some(dir) = config_dir()
                .map(|d| d.join("cache").join("projects").join(&entry.id))
            {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        // Drop the entry from the on-disk index first: save_projects() merges
        // with what is already there, which would otherwise resurrect it (and
        // the 1s projects.json watcher would put it back on the dashboard).
        remove_project_from_disk(&entry.id, &entry.path);
        save_projects(&self.projects);
    }

    /// Add/update a glossary entry from a string's source + translation.
    fn add_to_glossary(&mut self, idx: usize) {
        let Some(table) = self.table.as_ref() else { return };
        let Some(s) = table.strings.get(idx) else { return };
        let Some(target) = s.translation.clone().filter(|t| !t.is_empty()) else {
            return;
        };
        let source = s.source.clone();

        match self.glossary.entries.iter_mut().find(|e| e.source == source) {
            Some(existing) => existing.target = target.clone(),
            None => self.glossary.entries.push(GlossaryEntry {
                source: source.clone(),
                target: target.clone(),
            }),
        }
        if let Some(id) = self.current_project_id() {
            if let Some(path) = self.glossary_path(&id) {
                if let Err(e) = save_glossary(&path, &self.glossary) {
                    eprintln!("[mima] glossary save failed: {e}");
                }
            }
        }
        self.log(format!(
            "Glossary: {} → {}",
            source.chars().take(24).collect::<String>(),
            target.chars().take(24).collect::<String>()
        ));
    }

    /// Show a transient toast that dismisses itself after a few seconds.
    fn toast(&mut self, kind: ToastKind, message: impl Into<String>, cx: &mut gpui::Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toast = Some(Toast {
            message: message.into(),
            kind,
            id,
        });
        cx.notify();
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.toast.as_ref().map(|t| t.id) == Some(id) {
                        state.toast = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// A small pill button that copies a value and shows a confirmation toast.
    fn copy_button(
        &self,
        id: &'static str,
        value: String,
        message: &'static str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        gpui::div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .text_xs()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(text_secondary()))
            .hover(|s| s.bg(rgb(border())))
            .on_click(cx.listener(move |state: &mut Self, _ev, _w, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                state.toast(ToastKind::Info, message, cx);
                cx.notify();
            }))
            .child("Copy")
    }

    /// A labelled row with a copy button for a client-specific MCP snippet.
    fn mcp_client_row(
        &self,
        label: &'static str,
        hint: &'static str,
        id: &'static str,
        value: String,
        message: &'static str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(label),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(hint),
                    ),
            )
            .child(gpui::div().flex_1())
            .child(self.copy_button(id, value, message, cx))
    }

    /// Commit the port text field, restart the embedded MCP server, persist.
    fn apply_mcp_port(&mut self, cx: &mut gpui::Context<Self>) {
        let text = self
            .mcp_port_edit
            .clone()
            .unwrap_or_else(|| self.settings.mcp_port.to_string());
        let port = match text.trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                self.toast(
                    ToastKind::Error,
                    "MCP port must be between 1 and 65535",
                    cx,
                );
                return;
            }
        };

        self.mcp_port_edit = None;

        if port == self.settings.mcp_port {
            self.toast(
                ToastKind::Info,
                format!("MCP server already uses port {port}"),
                cx,
            );
            cx.notify();
            return;
        }

        if let Some(mut server) = self.mcp_server.take() {
            server.stop();
        }
        self.settings.mcp_port = port;
        save_settings(&self.settings);

        let (status, server) = start_mcp_server(port);
        let failed = matches!(&status, McpStatus::Error(_));
        self.mcp_status = status;
        self.mcp_server = server;

        let message = match &self.mcp_status {
            McpStatus::Listening => format!("MCP server listening on {port}"),
            McpStatus::Error(e) => format!("MCP server error: {e}"),
        };
        self.toast(
            if failed {
                ToastKind::Error
            } else {
                ToastKind::Info
            },
            message,
            cx,
        );
        cx.notify();
    }

    /// Translate every file that still has untranslated strings, one file
    /// after another (batches continue back-to-back).
    fn translate_project(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(table) = self.table.as_ref() else { return };
        let mut files: Vec<String> = self
            .groups
            .iter()
            .filter(|(_, v)| {
                v.iter().any(|&i| {
                    table.strings[i]
                        .translation
                        .as_deref()
                        .unwrap_or("")
                        .is_empty()
                })
            })
            .map(|(f, _)| f.clone())
            .collect();
        files.sort();
        if files.is_empty() {
            self.toast(ToastKind::Info, "Everything is already translated", cx);
            cx.notify();
            return;
        }
        self.project_total_files = files.len();
        self.project_queue = files;
        self.project_index = 0;
        self.project_running = true;
        self.translate_next_file(cx);
    }

    fn translate_next_file(&mut self, cx: &mut gpui::Context<Self>) {
        loop {
            if !self.project_running {
                return;
            }
            if self.project_queue.is_empty() {
                self.project_running = false;
                self.toast(
                    ToastKind::Info,
                    format!(
                        "Project translation finished — {} files",
                        self.project_total_files
                    ),
                    cx,
                );
                cx.notify();
                return;
            }
            let file = self.project_queue.remove(0);
            self.project_index += 1;
            self.selected_file = Some(file.clone());

            let todo: Vec<usize> = match (self.table.as_ref(), self.groups.get(&file)) {
                (Some(table), Some(indices)) => indices
                    .iter()
                    .filter(|&&i| {
                        table.strings[i]
                            .translation
                            .as_deref()
                            .unwrap_or("")
                            .is_empty()
                    })
                    .copied()
                    .collect(),
                _ => Vec::new(),
            };
            if todo.is_empty() {
                continue;
            }
            let desc = format!(
                "{} (project {}/{})",
                file, self.project_index, self.project_total_files
            );
            self.translate_indices(todo, desc, cx);
            return;
        }
    }

    fn translate_section(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(table) = self.table.as_ref() else { return };
        let Some(file) = self.selected_file.clone() else { return };
        let Some(indices) = self.groups.get(&file).cloned() else { return };
        let todo: Vec<usize> = indices
            .into_iter()
            .filter(|&i| {
                table.strings[i]
                    .translation
                    .as_deref()
                    .unwrap_or("")
                    .is_empty()
            })
            .collect();
        if todo.is_empty() {
            self.log(format!("No untranslated strings in {file}"));
            self.toast(
                ToastKind::Info,
                format!("{file} is already fully translated"),
                cx,
            );
            cx.notify();
            return;
        }
        self.translate_indices(todo, format!("{file}"), cx);
    }

    /// Retranslate every string in the selected file, including translated ones.
    fn retranslate_file(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(file) = self.selected_file.clone() else { return };
        let Some(indices) = self.groups.get(&file).cloned() else { return };
        self.translate_indices(indices, format!("{file} (full)"), cx);
    }

    /// Translate a specific set of string indices via Ollama.
    fn translate_indices(
        &mut self,
        indices: Vec<usize>,
        desc: String,
        cx: &mut gpui::Context<Self>,
    ) {
        self.translate_indices_with(indices, desc, None, cx);
    }

    /// Translate specific indices, optionally with a model other than the
    /// configured default.
    fn translate_indices_with(
        &mut self,
        indices: Vec<usize>,
        desc: String,
        model_override: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.ai_running {
            self.toast(ToastKind::Info, "Translation is already running", cx);
            return;
        }
        let Some(table) = self.table.as_ref() else { return };
        let items: Vec<TranslateItem> = indices
            .iter()
            .filter(|&&i| i < table.strings.len())
            .map(|&i| TranslateItem {
                id: i.to_string(),
                text: table.strings[i].source.clone(),
                keep: table.strings[i].keep.clone(),
                fix: table.strings[i].problems.clone(),
            })
            .collect();

        if items.is_empty() {
            self.log("Nothing to translate");
            self.toast(ToastKind::Info, "Nothing to translate here", cx);
            cx.notify();
            return;
        }

        let host = self.settings.url();

        // Don't start a run against a host we already know is offline: every
        // batch would fail instantly and the window would look frozen.
        if self.ollama_ok == Some(false) {
            self.toast(
                ToastKind::Error,
                format!(
                    "Ollama is not reachable at {host} — start it with `ollama serve`"
                ),
                cx,
            );
            return;
        }

        // Verify reachability before queueing any work. The footer cache can be
        // up to 10s stale, and a dead host would fail every batch instantly.
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move { ollama_tags(&host) })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(names) => {
                            state.ollama_ok = Some(true);
                            state.models = names;
                            state.models_status = ModelsStatus::Loaded;
                            // A second click may have started a run while
                            // this check was in flight.
                            if !state.ai_running {
                                state.start_translation(
                                    items,
                                    desc,
                                    model_override,
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            state.ollama_ok = Some(false);
                            state.models = Vec::new();
                            state.models_status = ModelsStatus::Error(e.to_string());
                            state.log(format!("Ollama unreachable: {e}"));
                            state.toast(
                                ToastKind::Error,
                                "Ollama is not running — start it with `ollama serve`, then try again",
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Start an Ollama translation run. The caller has already built the item
    /// list and confirmed the host is reachable.
    fn start_translation(
        &mut self,
        items: Vec<TranslateItem>,
        desc: String,
        model_override: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) {
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        let glossary_entries: Vec<GlossaryEntry> = relevant_entries(&self.glossary, &texts)
            .into_iter()
            .cloned()
            .collect();

        let lock = match self
            .current_project_id()
            .and_then(|id| self.cache_path(&id))
            .map(|cache| mima_core::TranslationLock::acquire(&cache))
            .transpose()
        {
            Ok(lock) => lock,
            Err(e) => {
                self.toast(
                    ToastKind::Error,
                    format!("Cannot start translation: {e}"),
                    cx,
                );
                return;
            }
        };
        self.translation_lock = lock;

        self.ai_running = true;
        self.ai_paused = false;
        self.ai_started = Some(std::time::Instant::now());
        let control = mima_core::TranslateControl::new();
        self.ai_control = Some(control.clone());
        self.log(format!(
            "AI: translating {} strings from {} ({} glossary terms)",
            items.len(),
            desc,
            glossary_entries.len()
        ));
        cx.notify();

        let host = self.settings.url();
        let model = model_override.unwrap_or_else(|| self.settings.model.clone());
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style()).to_string();
        let think = self.settings.think;
        let batch_size = self.settings.batch_size.max(1);
        let engine = self.engine_id;
        let prompt = load_prompt_template(engine);

        self.ai_done = 0;
        self.ai_total = items.len();
        self.ai_processed = 0;
        self.ai_finish_at = None;
        self.ai_paused_at = None;
        self.ai_paused_total = std::time::Duration::ZERO;

        // Run Ollama on a background thread; deliver each batch as it finishes
        // so progress is visible and persisted immediately.
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let (tx, rx) = async_channel::unbounded::<mima_core::BatchOutcome>();
                let job = cx.background_spawn(async move {
                    let opts = mima_core::translate::TranslateOptions {
                        host: &host,
                        model: &model,
                        source_lang: &source_lang,
                        target_lang: &target_lang,
                        instruction: &instruction,
                        glossary: &glossary_entries,
                        engine,
                        prompt_override: prompt.as_deref(),
                        think,
                    };
                    let mut on_batch = move |outcome: mima_core::BatchOutcome| {
                        let _ = tx.try_send(outcome);
                    };
                    translate_batch(&opts, &items, batch_size, &control, &mut on_batch)
                });

                while let Ok(outcome) = rx.recv().await {
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.apply_batch(outcome);
                        cx.notify();
                    });
                }

                let err = job.await.err();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.finish_translation(err, cx);
                });
            }
        })
        .detach();
    }

    /// Write the current translations into the game's data files. The
    /// original files are backed up first so Undo can restore them exactly.
    fn apply_translations(&mut self, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before applying",
                cx,
            );
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            self.toast(ToastKind::Error, "Project cache folder is unavailable", cx);
            return;
        };
        let engine = self.engine_id;
        let mut translations: Vec<(String, String)> = Vec::new();
        if let Some(table) = self.table.as_mut() {
            for s in &mut table.strings {
                let raw = s.translation.clone().unwrap_or_default();
                if raw.trim().is_empty() {
                    continue;
                }
                let text = if engine == EngineId::Kirikiri {
                    mima_core::guard::enforce(&s.source, &s.keep, &raw).text
                } else {
                    raw.clone()
                };
                if text != raw {
                    s.translation = Some(text.clone());
                }
                translations.push((s.key.clone(), text));
            }
        }

        let mut keys: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for (key, regions) in &self.image_text {
            let has_changed = regions.iter().any(|r| {
                let tr = r.translation.as_deref().unwrap_or("").trim();
                !tr.is_empty() && tr != r.text.trim()
            });
            if has_changed {
                keys.insert(key.clone());
            }
        }
        let image_records: Vec<ImageRecord> = keys
            .into_iter()
            .map(|key| ImageRecord {
                texts: self.image_text.get(&key).cloned().unwrap_or_default(),
                include: self.image_include.get(&key).cloned().unwrap_or_default(),
                exclude: self.image_exclude.get(&key).cloned().unwrap_or_default(),
                key,
            })
            .collect();
        let image_text_count: usize = image_records
            .iter()
            .flat_map(|record| record.texts.iter())
            .filter(|r| {
                let tr = r.translation.as_deref().unwrap_or("").trim();
                !tr.is_empty() && tr != r.text.trim()
            })
            .count();

        if translations.is_empty() && image_text_count == 0 {
            self.toast(ToastKind::Info, "No translations to apply yet", cx);
            return;
        }

        let total = translations.len() + image_text_count;
        let wrap_dialogue = self.settings.wrap_dialogue;
        let check_dir = backup_dir.clone();
        self.log("Applying translations to the game…");
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let options = mima_core::ApplyOptions { wrap_dialogue };
                let result = cx
                    .background_spawn(async move {
                        let strings = if translations.is_empty() {
                            Ok(mima_core::ApplyReport {
                                applied: 0,
                                files: 0,
                            })
                        } else if engine == EngineId::Kirikiri {
                            mima_core::apply_kirikiri(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else if engine == EngineId::RenPy {
                            mima_core::apply_renpy(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else {
                            mima_core::apply_rpgm_opts(
                                &root,
                                &translations,
                                &backup_dir,
                                &options,
                            )
                        };
                        let images = if image_records.is_empty() {
                            Ok(mima_core::ImageApplyReport {
                                applied: 0,
                                files: 0,
                            })
                        } else {
                            mima_core::apply_images(
                                &root,
                                &image_records,
                                &backup_dir,
                            )
                        };
                        match (strings, images) {
                            (Ok(strings), Ok(images)) => Ok((strings, images)),
                            (Err(e), _) | (_, Err(e)) => Err(e),
                        }
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok((strings, images)) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            // Refresh the cache's mtime: the data files just
                            // changed, and a stale cache would be re-extracted
                            // from the translated game, losing the originals.
                            state.save_project_cache();
                            state.record_project();
                            let applied = strings.applied + images.applied;
                            let files = strings.files + images.files;
                            let mut parts = Vec::new();
                            if strings.applied > 0 {
                                parts.push(format!(
                                    "{} text strings",
                                    strings.applied
                                ));
                            }
                            if images.applied > 0 {
                                parts.push(format!(
                                    "{} image text items",
                                    images.applied
                                ));
                            }
                            let detail = if parts.is_empty() {
                                "0 translations".to_string()
                            } else {
                                parts.join(" + ")
                            };
                            state.log(format!(
                                "Applied {detail} to {files} files (originals backed up)"
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Applied {applied}/{total} translations to {files} files — Undo restores the originals"
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                state.reload_image_preview(rel, cx);
                            }
                        }
                        Err(e) => {
                            state.log(format!("Apply failed: {e}"));
                            state.toast(ToastKind::Error, format!("Apply failed: {e}"), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Restore the original game files kept by the last Apply.
    fn undo_translations(&mut self, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before undoing",
                cx,
            );
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            return;
        };
        if !mima_core::is_applied(&backup_dir) {
            self.toast(ToastKind::Info, "No applied translations to undo", cx);
            return;
        }

        self.log("Restoring original game files…");
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_rpgm(&root, &backup_dir)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(report) => {
                            state.translations_applied = false;
                            // Keep the cache newer than the restored files so
                            // the next launch reuses it instead of extracting.
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored {} original game files",
                                report.files
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Restored {} original game files — translations are still saved in Mima",
                                    report.files
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                state.reload_image_preview(rel, cx);
                            }
                        }
                        Err(e) => {
                            state.log(format!("Undo failed: {e}"));
                            state.toast(ToastKind::Error, format!("Undo failed: {e}"), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Cancel the MCP-started job currently shown in the header.
    fn cancel_mcp_translation(&mut self, cx: &mut gpui::Context<Self>) {
        match mima_mcp::jobs::cancel(None) {
            Ok(value) => {
                let status = value
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("cancelling");
                if let Some(job) = self.mcp_job.as_mut() {
                    job.status = status.to_string();
                }
                self.log("MCP translation: cancelling after the current batch…");
                self.toast(
                    ToastKind::Info,
                    "Cancelling MCP translation after the current batch",
                    cx,
                );
            }
            Err(e) => {
                self.toast(
                    ToastKind::Error,
                    format!("Cannot cancel MCP translation: {e}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Restore one applied file (e.g. a plugin script) from its backup.
    fn undo_applied_file(&mut self, file: String, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before restoring files",
                cx,
            );
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            return;
        };

        let display = file
            .strip_prefix("root:")
            .unwrap_or(file.as_str())
            .to_string();
        self.log(format!("Restoring {display}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let file_for_task = file.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_file_rpgm(&root, &backup_dir, &file_for_task)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(report) => {
                            state.translations_applied = state
                                .current_project_id()
                                .and_then(|id| state.backup_dir(&id))
                                .map(|dir| mima_core::is_applied(&dir))
                                .unwrap_or(false);
                            // Keep the cache newer than the restored file so
                            // the next launch reuses the saved translations.
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored {} ({} file(s) still applied)",
                                report.file, report.remaining
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Restored {display} — {} file(s) still applied",
                                    report.remaining
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                if report.file == format!("root:{rel}") {
                                    state.reload_image_preview(rel, cx);
                                }
                            }
                        }
                        Err(e) => {
                            state.log(format!("Restore failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Restore failed: {e}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Diagnostic mode: cycle through every file section once per second.
    fn sim_files(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut round = 0usize;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    let files: Vec<String> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let mut f: Vec<String> = state.groups.keys().cloned().collect();
                            f.sort();
                            f
                        })
                        .unwrap_or_default();
                    if files.is_empty() {
                        continue;
                    }
                    let file = files[round % files.len()].clone();
                    round += 1;
                    eprintln!("[mima] SIM select {file}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.selected_file = Some(file.clone());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: show one string at a time, logging it first.
    fn sim_strings(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let group = std::env::var("MIMA_SIM_GROUP").unwrap_or_default();
                let mut step = 0usize;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(300))
                        .await;
                    let pair: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let idxs: Vec<usize> = if group.is_empty() {
                                (0..table.strings.len()).collect()
                            } else {
                                (0..table.strings.len())
                                    .filter(|&j| table.strings[j].key.contains(&group))
                                    .collect()
                            };
                            if idxs.is_empty() {
                                return None;
                            }
                            let j = idxs[step % idxs.len()];
                            Some((
                                j,
                                table.strings[j]
                                    .source
                                    .chars()
                                    .take(70)
                                    .collect::<String>(),
                            ))
                        })
                        .ok()
                        .flatten();
                    let Some((j, snippet)) = pair else {
                        step += 1;
                        continue;
                    };
                    eprintln!("[mima] SIM string {j}: {snippet:?}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.sim_rows = Some(vec![j]);
                        cx.notify();
                    });
                    step += 1;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: open the editor on a Map002 string and commit it.
    fn sim_edit(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let found: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let idx = table
                                .strings
                                .iter()
                                .position(|s| s.key.contains("Map002"))?;
                            Some((
                                idx,
                                table.strings[idx].translation.clone().unwrap_or_default(),
                            ))
                        })
                        .ok()
                        .flatten();
                    let Some((idx, current)) = found else { continue };
                    let group = this
                        .read_with(&cx, |state: &AppState, _| {
                            state
                                .groups
                                .iter()
                                .find(|(_, v)| v.contains(&idx))
                                .map(|(k, _)| k.clone())
                        })
                        .ok()
                        .flatten();
                    eprintln!("[mima] SIM edit {idx} current={current:?}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        if let Some(g) = group {
                            state.selected_file = Some(g);
                        }
                        state.editing = Some(EditState::new(
                            idx,
                            format!("{current}[edited]"),
                            0,
                        ));
                        if std::env::var("MIMA_SIM_SELECT").is_ok() {
                            if let Some(e) = state.editing.as_mut() {
                                e.anchor = Some(2);
                                e.cursor =
                                    20.min(e.buffer.chars().count());
                            }
                        }
                        cx.notify();
                    });
                    if std::env::var("MIMA_SIM_EDIT_HOLD").is_ok() {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(3600))
                            .await;
                    } else {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(8))
                            .await;
                    }
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.commit_edit(cx);
                        cx.notify();
                    });
                    let saved: Option<String> = this
                        .read_with(&cx, |state: &AppState, _| {
                            state
                                .table
                                .as_ref()
                                .and_then(|t| t.strings.get(idx))
                                .and_then(|s| s.translation.clone())
                        })
                        .ok()
                        .flatten();
                    eprintln!("[mima] SIM edit saved={saved:?}");
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: show string/file context menus alternately.
    fn sim_menu(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut toggle = false;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let info: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let file = state.selected_file.clone()?;
                            let idx = *state.groups.get(&file)?.first()?;
                            let _ = table;
                            Some((idx, file))
                        })
                        .ok()
                        .flatten();
                    if let Some((idx, file)) = info {
                        let target = if toggle {
                            MenuTarget::File(file)
                        } else {
                            MenuTarget::String(idx)
                        };
                        toggle = !toggle;
                        eprintln!("[mima] SIM menu {target:?}");
                        let _ = this.update(&mut cx, |state: &mut Self, cx| {
                            state.menu = Some(ContextMenuState {
                                target,
                                x: 600.0,
                                y: 260.0,
                                submenu_open: false,
                            });
                            cx.notify();
                        });
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(7))
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.menu = None;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: translate the selected file once after loading.
    fn sim_translate(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(4))
                    .await;
                let single = std::env::var("MIMA_SIM_TRANSLATE_ONE").is_ok();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if single {
                        let idx = state.table.as_ref().and_then(|t| {
                            t.strings.iter().position(|s| {
                                s.translation.as_deref().unwrap_or("").is_empty()
                                    && !s.source.trim().is_empty()
                            })
                        });
                        if let Some(idx) = idx {
                            eprintln!("[mima] SIM translate one {idx}");
                            state.translate_indices(vec![idx], "single".into(), cx);
                        }
                    } else if state.table.is_some() {
                        state.translate_section(cx);
                    }
                    cx.notify();
                });

                // Diagnostic: cancel after N seconds (MIMA_SIM_CANCEL_AFTER).
                if let Some(secs) = std::env::var("MIMA_SIM_CANCEL_AFTER")
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(secs))
                        .await;
                    eprintln!("[mima] SIM cancel after {secs}s");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        if let Some(c) = &state.ai_control {
                            c.cancel();
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    /// Apply one finished batch to state and persist it immediately.
    fn apply_batch(&mut self, outcome: mima_core::BatchOutcome) {
        let got = outcome.results.len();
        let lost = outcome.failed_ids.len();
        if let Some(table) = self.table.as_mut() {
            for r in outcome.results {
                if let Ok(idx) = r.id.parse::<usize>() {
                    if let Some(s) = table.strings.get_mut(idx) {
                        s.translation = Some(r.text);
                        s.origin = mima_core::model::Origin::Machine;
                        s.problems = r.problems;
                    }
                }
            }
            for id in &outcome.failed_ids {
                if let Ok(idx) = id.parse::<usize>() {
                    if let Some(s) = table.strings.get_mut(idx) {
                        if s.translation.as_deref().unwrap_or("").is_empty() {
                            s.problems = vec!["no answer".into()];
                        }
                    }
                }
            }
        }
        self.ai_done += got;
        self.ai_processed += outcome.sent;
        let _ = lost;
        self.recompute_eta();
        // Persist after every batch: a crash or close loses at most one batch.
        self.save_project_cache();
    }

    /// Active (non-paused) time spent on the current run.
    fn ai_active_elapsed(&self) -> std::time::Duration {
        let Some(started) = self.ai_started else {
            return std::time::Duration::ZERO;
        };
        let mut elapsed = started.elapsed().saturating_sub(self.ai_paused_total);
        if let Some(paused_at) = self.ai_paused_at {
            elapsed = elapsed.saturating_sub(paused_at.elapsed());
        }
        elapsed
    }

    /// Recompute the finish deadline from the current average pace. This is
    /// only done when a batch finishes (or on resume), so the ETA ticks down
    /// smoothly instead of creeping up while the next batch is in flight.
    fn recompute_eta(&mut self) {
        let remaining = self.ai_total.saturating_sub(self.ai_processed);
        if remaining == 0 {
            self.ai_finish_at = Some(std::time::Instant::now());
            return;
        }
        if self.ai_processed == 0 {
            self.ai_finish_at = None;
            return;
        }
        let per = self.ai_active_elapsed().as_secs_f64() / self.ai_processed as f64;
        let eta = std::time::Duration::from_secs_f64(per * remaining as f64);
        self.ai_finish_at = Some(std::time::Instant::now() + eta);
    }

    /// One-line progress: counts, elapsed time and ETA.
    fn ai_status_text(&self) -> String {
        let done = self.ai_done;
        let total = self.ai_total;
        let elapsed = self.ai_active_elapsed().as_secs();
        let elapsed_s = fmt_secs(elapsed);
        let file_pos = if self.project_running && self.project_total_files > 0 {
            format!(" · file {}/{}", self.project_index, self.project_total_files)
        } else {
            String::new()
        };
        if self.ai_paused {
            return format!("Paused — {done}/{total} · {elapsed_s} elapsed{file_pos}");
        }
        let Some(finish_at) = self.ai_finish_at else {
            return format!(
                "Translating… 0/{total} · {elapsed_s} · estimating…{file_pos}"
            );
        };
        let eta = finish_at
            .saturating_duration_since(std::time::Instant::now())
            .as_secs();
        format!(
            "Translating… {done}/{total} · {elapsed_s} elapsed · ~{} left{file_pos}",
            fmt_secs(eta)
        )
    }

    /// Recompute search hits for the current query (source + translation,
    /// case-insensitive).
    fn run_search(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        let mut hits: Vec<(String, Vec<usize>)> = Vec::new();
        if !query.is_empty() {
            if let Some(table) = self.table.as_ref() {
                for (file, indices) in self.groups.iter() {
                    let mut v = Vec::new();
                    for &i in indices {
                        let s = &table.strings[i];
                        let hay_src = s.source.to_lowercase();
                        let hay_tr = s
                            .translation
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase();
                        let hay_key = s.key.to_lowercase();
                        if hay_src.contains(&query)
                            || hay_tr.contains(&query)
                            || hay_key.contains(&query)
                        {
                            v.push(i);
                        }
                    }
                    if !v.is_empty() {
                        hits.push((file.clone(), v));
                    }
                }
            }
            hits.sort_by(|a, b| a.0.cmp(&b.0));
        }

        if !hits.is_empty() {
            let keep = self
                .selected_file
                .as_ref()
                .map(|f| hits.iter().any(|(name, _)| name == f))
                .unwrap_or(false);
            if !keep {
                self.selected_file = Some(hits[0].0.clone());
            }
        }
        self.search_hits = hits;
    }

    fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_hits.clear();
        self.search_sel_all = false;
    }

    /// Switch the project editor sidebar between Strings and Images.
    fn set_project_tab(&mut self, tab: ProjectTab, cx: &mut gpui::Context<Self>) {
        if self.project_tab == tab {
            return;
        }
        if self.editing.is_some() {
            self.commit_edit(cx);
        }
        self.project_tab = tab;
        if tab == ProjectTab::Images {
            self.ensure_images_loaded(cx);
        }
        cx.notify();
    }

    fn ensure_images_loaded(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        if self.image_scan_root.as_deref() == Some(root.as_str()) {
            return;
        }
        self.rescan_images(cx);
    }

    /// Scan the game's `img/` tree in the background and build the visible
    /// file tree rows. Safe to call repeatedly (e.g. the refresh button).
    fn rescan_images(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.image_scan_gen = self.image_scan_gen.wrapping_add(1);
        let gen = self.image_scan_gen;
        self.image_scan_root = Some(root.clone());
        self.image_loading = true;
        self.image_count = 0;
        self.image_tree = ImageDirNode::default();
        self.image_rows.clear();
        self.image_all_files.clear();
        self.image_expanded.clear();
        self.selected_image = None;
        self.image_preview = None;
        self.image_scroll = gpui::UniformListScrollHandle::new();
        self.image_text_loading.clear();
        self.image_text_errors.clear();
        self.image_translate_loading.clear();
        self.image_ai_preview_path = None;
        self.image_apply_busy = None;
        self.area_rename = None;
        self.text_style_edit = None;
        self.rotation_slider_dragging = false;
        self.selected_ocr_item = None;
        self.image_box_drag = None;
        self.image_pan_drag = None;
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.image_tool = ImageTool::Box;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let scan_root = root.clone();
                let assets = cx
                    .background_spawn(async move {
                        mima_core::images::scan_image_assets(std::path::Path::new(&scan_root))
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.image_scan_gen != gen
                        || state.game_path.as_deref() != Some(root.as_str())
                        || state.image_scan_root.as_deref() != Some(root.as_str())
                    {
                        return;
                    }
                    state.image_loading = false;
                    state.image_count = assets.len();
                    state.image_all_files = assets.iter().map(|a| a.rel_path.clone()).collect();
                    state.image_tree = build_image_tree(&assets);
                    state.image_expanded.clear();
                    if state.image_tree.dirs.contains_key("img") {
                        state.image_expanded.insert("img".to_string());
                    }
                    if state.image_tree.dirs.contains_key("game") {
                        state.image_expanded.insert("game".to_string());
                    }
                    if state
                        .image_tree
                        .dirs
                        .get("www")
                        .and_then(|www| www.dirs.get("img"))
                        .is_some()
                    {
                        state.image_expanded.insert("www".to_string());
                        state.image_expanded.insert("www/img".to_string());
                    }
                    state.recompute_image_rows();
                    state.log(format!("Loaded {} image assets", assets.len()));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn recompute_image_rows(&mut self) {
        let mut rows = Vec::new();
        flatten_image_tree(
            &self.image_tree,
            "",
            0,
            &self.image_expanded,
            &mut rows,
        );
        self.image_rows = rows;
    }

    fn toggle_image_dir(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        if !self.image_expanded.remove(&path) {
            self.image_expanded.insert(path);
        }
        self.recompute_image_rows();
        cx.notify();
    }

    fn reset_image_view(&mut self) {
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.image_pan_drag = None;
    }

    fn clamp_image_pan(&mut self) {
        let Some((img_w, img_h)) = self
            .image_preview
            .as_ref()
            .and_then(|preview| match &preview.state {
                ImagePreviewStatus::Ready(info) => match (info.width, info.height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
                    _ => None,
                },
                _ => None,
            })
        else {
            return;
        };
        let Some((stage_w, stage_h)) = self.image_stage_size.get() else {
            return;
        };
        if stage_w <= 0.0 || stage_h <= 0.0 {
            return;
        }
        let base = (stage_w / img_w).min(stage_h / img_h).max(0.01);
        let scale = base * self.image_zoom;
        let disp_w = img_w * scale;
        let disp_h = img_h * scale;
        let max_x = ((disp_w - stage_w) / 2.0).max(0.0);
        let max_y = ((disp_h - stage_h) / 2.0).max(0.0);
        self.image_pan.0 = self.image_pan.0.clamp(-max_x, max_x);
        self.image_pan.1 = self.image_pan.1.clamp(-max_y, max_y);
    }

    fn zoom_image_at(&mut self, pointer_x: f32, pointer_y: f32, factor: f32) {
        let Some((img_w, img_h)) = self
            .image_preview
            .as_ref()
            .and_then(|preview| match &preview.state {
                ImagePreviewStatus::Ready(info) => match (info.width, info.height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
                    _ => None,
                },
                _ => None,
            })
        else {
            return;
        };
        let Some((stage_w, stage_h)) = self.image_stage_size.get() else {
            return;
        };
        let base = (stage_w / img_w).min(stage_h / img_h).max(0.01);
        let old_zoom = self.image_zoom;
        let new_zoom = (old_zoom * factor).clamp(0.25, 8.0);
        if (new_zoom - old_zoom).abs() < 0.0001 {
            return;
        }
        let (ox, oy) = if let Some(bounds) = self.image_stage_bounds.get() {
            let scx: f32 = bounds.origin.x.into();
            let scy: f32 = bounds.origin.y.into();
            let fcx = scx + f32::from(bounds.size.width) / 2.0 + self.image_pan.0;
            let fcy = scy + f32::from(bounds.size.height) / 2.0 + self.image_pan.1;
            (pointer_x - fcx, pointer_y - fcy)
        } else {
            let _ = base;
            (0.0, 0.0)
        };
        let ratio = new_zoom / old_zoom;
        self.image_pan.0 += ox * (1.0 - ratio);
        self.image_pan.1 += oy * (1.0 - ratio);
        self.image_zoom = new_zoom;
        self.clamp_image_pan();
    }

    fn select_image(&mut self, rel_path: String, cx: &mut gpui::Context<Self>) {
        if self.selected_image.as_deref() == Some(rel_path.as_str())
            && matches!(
                self.image_preview.as_ref().map(|preview| &preview.state),
                Some(ImagePreviewStatus::Ready(_)) | Some(ImagePreviewStatus::Loading)
            )
        {
            return;
        }
        self.selected_image = Some(rel_path.clone());
        self.selected_ocr_item = None;
        self.image_box_drag = None;
        self.image_pan_drag = None;
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.reload_image_preview(rel_path, cx);
    }

    /// Arrow-key navigation in the image viewer: move to the previous/next
    /// image file. Expands collapsed folders as needed so the selected image
    /// stays visible in the sidebar tree.
    fn step_selected_image(&mut self, delta: isize, cx: &mut gpui::Context<Self>) {
        let files: Vec<String> = if !self.image_all_files.is_empty() {
            self.image_all_files.clone()
        } else {
            self.image_rows
                .iter()
                .filter(|row| !row.is_dir)
                .map(|row| row.path.clone())
                .collect()
        };
        if files.is_empty() {
            return;
        }
        let current = self
            .selected_image
            .as_deref()
            .and_then(|selected| files.iter().position(|p| p == selected));
        let target = match current {
            Some(pos) => {
                let next = pos as isize + delta;
                if next < 0 || next >= files.len() as isize {
                    return;
                }
                next as usize
            }
            None => {
                if delta >= 0 {
                    0
                } else {
                    files.len() - 1
                }
            }
        };
        let path = files[target].clone();
        // Reveal the target's ancestor folders in the sidebar tree.
        let parts: Vec<&str> = path.split('/').collect();
        let mut prefix = String::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            self.image_expanded.insert(prefix.clone());
        }
        self.recompute_image_rows();
        if let Some(row) = self
            .image_rows
            .iter()
            .position(|row| !row.is_dir && row.path == path)
        {
            self.image_scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Center);
        }
        self.select_image(path, cx);
    }

    /// Reload the decrypted preview for `rel_path` from disk. Used when
    /// selecting an image and after Apply/Undo changes the live asset.
    fn reload_image_preview(&mut self, rel_path: String, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.image_ai_preview_path = None;
        self.image_preview = Some(ImagePreviewState {
            rel_path: rel_path.clone(),
            state: ImagePreviewStatus::Loading,
        });
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let load_root = root.clone();
                let load_rel = rel_path.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::images::load_image_preview(
                            std::path::Path::new(&load_root),
                            &load_rel,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path.as_deref() != Some(root.as_str())
                        || state.selected_image.as_deref() != Some(rel_path.as_str())
                    {
                        return;
                    }
                    let status = match result {
                        Ok(info) => ImagePreviewStatus::Ready(info),
                        Err(e) => ImagePreviewStatus::Error(e.to_string()),
                    };
                    state.image_preview = Some(ImagePreviewState {
                        rel_path: rel_path.clone(),
                        state: status,
                    });
                    if state.image_show_ai_view {
                        state.refresh_ai_preview();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Ask the configured vision model to extract text from the selected
    /// image. Results are cached in memory per image for this project.
    fn extract_selected_image_text(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel_path) = self.selected_image.clone() else {
            return;
        };
        let Some(root) = self.game_path.clone() else {
            return;
        };
        if self.image_text_loading.contains(&rel_path) {
            return;
        }
        if self.image_translate_loading.contains(&rel_path) {
            self.toast(
                ToastKind::Info,
                "Wait for image text translation to finish",
                cx,
            );
            return;
        }
        let model = self.settings.model.trim().to_string();
        if model.is_empty() {
            self.toast(ToastKind::Error, "Select an Ollama model first", cx);
            return;
        }
        let host = self.settings.url();
        let include = self.image_include.get(&rel_path).cloned().unwrap_or_default();
        let exclude = self.image_exclude.get(&rel_path).cloned().unwrap_or_default();
        let gen = self.image_scan_gen;
        self.image_text_loading.insert(rel_path.clone());
        self.image_text_errors.remove(&rel_path);
        self.selected_ocr_item = None;
        self.image_box_drag = None;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let scan_root = root.clone();
                let scan_rel = rel_path.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::ocr::extract_image_text_with_regions(
                            std::path::Path::new(&scan_root),
                            &scan_rel,
                            &mima_core::ocr::OcrOptions {
                                host: &host,
                                model: &model,
                            },
                            &include,
                            &exclude,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path.as_deref() != Some(root.as_str())
                        || state.image_scan_gen != gen
                    {
                        return;
                    }
                    state.image_text_loading.remove(&rel_path);
                    match result {
                        Ok(mut regions) => {
                            let old = state
                                .image_text
                                .get(&rel_path)
                                .cloned()
                                .unwrap_or_default();
                            for region in regions.iter_mut() {
                                if region.translation.is_some() {
                                    continue;
                                }
                                let ncx = (region.x0 + region.x1) / 2.0;
                                let ncy = (region.y0 + region.y1) / 2.0;
                                let best = old
                                    .iter()
                                    .filter(|o| o.text == region.text)
                                    .min_by(|a, b| {
                                        let da = (((a.x0 + a.x1) / 2.0 - ncx).powi(2)
                                            + ((a.y0 + a.y1) / 2.0 - ncy).powi(2))
                                        .sqrt();
                                        let db = (((b.x0 + b.x1) / 2.0 - ncx).powi(2)
                                            + ((b.y0 + b.y1) / 2.0 - ncy).powi(2))
                                        .sqrt();
                                        da.partial_cmp(&db)
                                            .unwrap_or(std::cmp::Ordering::Equal)
                                    });
                                if let Some(old_region) = best {
                                    if !old_region
                                        .translation
                                        .as_deref()
                                        .unwrap_or("")
                                        .trim()
                                        .is_empty()
                                    {
                                        region.translation =
                                            old_region.translation.clone();
                                    }
                                    // Keep manual style overrides and any
                                    // previous AI color hints across re-detect.
                                    region.font = old_region.font.clone();
                                    region.fill_color = old_region.fill_color.clone();
                                    region.outline_color =
                                        old_region.outline_color.clone();
                                    if old_region.rotation.is_some() {
                                        region.rotation = old_region.rotation;
                                    }
                                    if region.ai_fill_color.is_none() {
                                        region.ai_fill_color =
                                            old_region.ai_fill_color.clone();
                                    }
                                    if region.ai_outline_color.is_none() {
                                        region.ai_outline_color =
                                            old_region.ai_outline_color.clone();
                                    }
                                    if region.ai_rotation.is_none() {
                                        region.ai_rotation = old_region.ai_rotation;
                                    }
                                }
                            }
                            state.log(format!(
                                "Extracted {} text item(s) from {rel_path}",
                                regions.len()
                            ));
                            state.image_text.insert(rel_path.clone(), regions);
                            state.save_images_cache();
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            eprintln!("[mima] image OCR failed for {rel_path}: {msg}");
                            state.log(format!("Image text extraction failed: {msg}"));
                            state.image_text_errors.insert(rel_path.clone(), msg.clone());
                            state.toast(ToastKind::Error, msg, cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Apply the current drag rectangle according to the active image tool.
    fn finish_image_box_drag(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(drag) = self.image_box_drag.take() else {
            return;
        };
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        let x0 = drag.start_x.min(drag.cur_x);
        let y0 = drag.start_y.min(drag.cur_y);
        let x1 = drag.start_x.max(drag.cur_x);
        let y1 = drag.start_y.max(drag.cur_y);
        let valid = x1 - x0 >= 2.0 && y1 - y0 >= 2.0;
        match self.image_tool {
            ImageTool::Box => {
                let Some(idx) = self.selected_ocr_item else {
                    cx.notify();
                    return;
                };
                let mut updated_text = None;
                if valid {
                    if let Some(regions) = self.image_text.get_mut(&rel) {
                        if let Some(region) = regions.get_mut(idx) {
                            region.x0 = x0;
                            region.y0 = y0;
                            region.x1 = x1;
                            region.y1 = y1;
                            updated_text = Some(region.text.clone());
                        }
                    }
                }
                if let Some(text) = updated_text {
                    self.log(format!("Updated text box for {text:?}"));
                    self.save_images_cache();
                }
            }
            ImageTool::Include => {
                if valid {
                    self.image_include
                        .entry(rel)
                        .or_default()
                        .push(ImageMaskRegion { x0, y0, x1, y1, name: String::new() });
                    self.log("Added check area — Re-detect to apply it");
                    self.save_images_cache();
                }
            }
            ImageTool::Exclude => {
                if valid {
                    let mask = ImageMaskRegion { x0, y0, x1, y1, name: String::new() };
                    if let Some(regions) = self.image_text.get_mut(&rel) {
                        regions.retain(|r| !region_covered_by_mask(r, &mask));
                    }
                    self.image_exclude.entry(rel.clone()).or_default().push(mask);
                    self.selected_ocr_item = None;
                    if self.image_show_ai_view {
                        self.refresh_ai_preview();
                    }
                    self.log("Added hidden area — Re-detect to refresh extracted text");
                    self.save_images_cache();
                }
            }
        }
        cx.notify();
    }

    /// Remove one detected text item and protect its pixels with a hidden
    /// area so it stays untouched on apply and won't be picked up again by a
    /// future OCR pass. The hidden area can be removed from the Areas list.
    fn hide_image_text(&mut self, rel: &str, index: usize, cx: &mut gpui::Context<Self>) {
        if self.image_text_loading.contains(rel)
            || self.image_translate_loading.contains(rel)
        {
            self.toast(
                ToastKind::Info,
                "Wait for the image task to finish before hiding text",
                cx,
            );
            return;
        }
        let removed = self
            .image_text
            .get_mut(rel)
            .and_then(|regions| (index < regions.len()).then(|| regions.remove(index)));
        let Some(region) = removed else {
            return;
        };
        match self.selected_ocr_item {
            Some(selected) if selected == index => self.selected_ocr_item = None,
            Some(selected) if selected > index => {
                self.selected_ocr_item = Some(selected - 1);
            }
            _ => {}
        }
        self.image_box_drag = None;
        let rw = (region.x1 - region.x0).max(1.0);
        let rh = (region.y1 - region.y0).max(1.0);
        let pad_x = (rw * 0.06).clamp(3.0, 12.0);
        let pad_y = (rh * 0.25).clamp(3.0, 10.0);
        let label: String = region.text.chars().take(28).collect();
        let mask = ImageMaskRegion {
            x0: (region.x0 - pad_x).clamp(0.0, 1000.0),
            y0: (region.y0 - pad_y).clamp(0.0, 1000.0),
            x1: (region.x1 + pad_x).clamp(0.0, 1000.0),
            y1: (region.y1 + pad_y).clamp(0.0, 1000.0),
            name: format!("Hidden: {label}"),
        };
        self.image_exclude
            .entry(rel.to_string())
            .or_default()
            .push(mask);
        if self.image_show_ai_view {
            self.refresh_ai_preview();
        }
        self.log(format!("Hidden text {:?} on {rel}", region.text));
        self.save_images_cache();
        cx.notify();
    }

    fn remove_image_mask(
        &mut self,
        rel: &str,
        include: bool,
        idx: usize,
        cx: &mut gpui::Context<Self>,
    ) {
        let removed = if include {
            self.image_include
                .get_mut(rel)
                .and_then(|items| (idx < items.len()).then(|| items.remove(idx)))
        } else {
            self.image_exclude
                .get_mut(rel)
                .and_then(|items| (idx < items.len()).then(|| items.remove(idx)))
        };
        if removed.is_some() {
            if !include && self.image_show_ai_view {
                self.refresh_ai_preview();
            }
            self.log(if include {
                "Removed check area"
            } else {
                "Removed hidden area"
            });
            self.save_images_cache();
        }
        cx.notify();
    }

    fn refresh_ai_preview(&mut self) {
        if !self.image_show_ai_view {
            self.image_ai_preview_path = None;
            return;
        }
        let Some(rel) = self.selected_image.clone() else {
            self.image_ai_preview_path = None;
            return;
        };
        let Some(root) = self.game_path.clone() else {
            self.image_ai_preview_path = None;
            return;
        };
        let exclude = self
            .image_exclude
            .get(&rel)
            .cloned()
            .unwrap_or_default();
        match mima_core::images::ai_view_preview(
            std::path::Path::new(&root),
            &rel,
            &exclude,
        ) {
            Ok(path) => self.image_ai_preview_path = Some(path),
            Err(e) => {
                eprintln!("[mima] AI view preview failed: {e}");
                self.image_ai_preview_path = None;
            }
        }
    }

    fn open_text_style_edit(
        &mut self,
        rel: String,
        index: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(region) = self
            .image_text
            .get(&rel)
            .and_then(|regions| regions.get(index))
            .cloned()
        else {
            return;
        };
        let fonts = self
            .game_path
            .as_ref()
            .map(|root| {
                mima_core::image_apply::list_game_fonts(std::path::Path::new(root))
            })
            .unwrap_or_default();
        let focus = cx.focus_handle();
        focus.focus(w);
        let rotation = mima_core::image_apply::effective_rotation(&region);
        self.rotation_slider_dragging = false;
        self.text_style_edit = Some(TextStyleEditState {
            rel_path: rel,
            index,
            fonts,
            font: region.font.clone(),
            fill: region.fill_color.clone().unwrap_or_default(),
            outline: region.outline_color.clone().unwrap_or_default(),
            rotation: format_rotation_degrees(rotation),
            rotation_auto: region.rotation.is_none(),
            active_field: 0,
            focus,
        });
        cx.notify();
    }

    fn commit_text_style_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.text_style_edit.take() else {
            return;
        };
        self.rotation_slider_dragging = false;
        let normalize_color = |raw: &str, allow_none: bool| -> Result<Option<String>, String> {
            let t = raw.trim();
            if t.is_empty() {
                return Ok(None);
            }
            if allow_none && t.eq_ignore_ascii_case("none") {
                return Ok(Some("none".to_string()));
            }
            let hex = t.strip_prefix('#').unwrap_or(t);
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                Ok(Some(format!("#{}", hex.to_ascii_lowercase())))
            } else {
                Err(format!(
                    "Use a #rrggbb color, blank for auto{}: {t}",
                    if allow_none { ", or 'none'" } else { "" }
                ))
            }
        };
        let fill = match normalize_color(&draft.fill, false) {
            Ok(v) => v,
            Err(msg) => {
                let mut restored = draft;
                restored.active_field = 0;
                self.text_style_edit = Some(restored);
                self.toast(ToastKind::Error, msg, cx);
                cx.notify();
                return;
            }
        };
        let outline = match normalize_color(&draft.outline, true) {
            Ok(v) => v,
            Err(msg) => {
                let mut restored = draft;
                restored.active_field = 1;
                self.text_style_edit = Some(restored);
                self.toast(ToastKind::Error, msg, cx);
                cx.notify();
                return;
            }
        };
        let rotation = {
            let raw = draft.rotation.trim();
            if raw.is_empty() {
                0.0_f32
            } else {
                match raw.parse::<f32>() {
                    Ok(v) if v.is_finite() && (-180.0..=180.0).contains(&v) => v,
                    _ => {
                        let mut restored = draft;
                        restored.active_field = 2;
                        self.text_style_edit = Some(restored);
                        self.toast(
                            ToastKind::Error,
                            "Rotation must be a number between -180 and 180",
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let mut updated = false;
        if let Some(regions) = self.image_text.get_mut(&draft.rel_path) {
            if let Some(region) = regions.get_mut(draft.index) {
                region.font = draft.font.clone();
                region.fill_color = fill;
                region.outline_color = outline;
                region.rotation = if draft.rotation_auto {
                    None
                } else {
                    Some(rotation)
                };
                updated = true;
            }
        }
        if updated {
            self.log("Updated text style");
            self.save_images_cache();
        }
        cx.notify();
    }

    fn image_is_applied(&self, rel: &str) -> bool {
        let entry = format!("root:{rel}");
        self.current_project_id()
            .and_then(|id| self.backup_dir(&id))
            .map(|dir| {
                mima_core::applied_files(&dir)
                    .iter()
                    .any(|f| f == &entry)
            })
            .unwrap_or(false)
    }

    fn apply_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_apply_busy.is_some() {
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            self.toast(ToastKind::Error, "Project cache folder is unavailable", cx);
            return;
        };
        let texts = self.image_text.get(&rel).cloned().unwrap_or_default();
        let has_changed = texts.iter().any(|r| {
            let tr = r.translation.as_deref().unwrap_or("").trim();
            !tr.is_empty() && tr != r.text.trim()
        });
        if !has_changed {
            self.toast(
                ToastKind::Info,
                "Translate the image text first (nothing new to apply)",
                cx,
            );
            return;
        }
        let record = ImageRecord {
            key: rel.clone(),
            include: self.image_include.get(&rel).cloned().unwrap_or_default(),
            exclude: self.image_exclude.get(&rel).cloned().unwrap_or_default(),
            texts,
        };
        let check_dir = backup_dir.clone();
        self.image_apply_busy = Some(rel.clone());
        self.log(format!("Applying translation to {rel}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::apply_images(&root, &[record], &backup_dir)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = None;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Applied {} image text item(s) to {rel}",
                                report.applied
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Applied image translation to {rel} — Undo restores the original"
                                ),
                                cx,
                            );
                            state.reload_image_preview(rel.clone(), cx);
                        }
                        Err(e) => {
                            state.log(format!("Image apply failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image apply failed: {e}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn undo_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_apply_busy.is_some() {
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            return;
        };
        let entry = format!("root:{rel}");
        if !mima_core::applied_files(&backup_dir)
            .iter()
            .any(|f| f == &entry)
        {
            self.toast(ToastKind::Info, "This image is not applied", cx);
            return;
        }
        let check_dir = backup_dir.clone();
        let rel_log = rel.clone();
        self.image_apply_busy = Some(rel);
        self.log(format!("Restoring original image {rel_log}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_file_rpgm(&root, &backup_dir, &entry)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = None;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored original image {} ({} files still applied)",
                                rel_log, report.remaining
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!("Restored {} to its original image", rel_log),
                                cx,
                            );
                            state.reload_image_preview(rel_log.clone(), cx);
                        }
                        Err(e) => {
                            state.log(format!("Image undo failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image undo failed: {e}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Translate the selected image's extracted text via Ollama and store the
    /// results next to each source string in `Images.jsonl`.
    fn translate_selected_image_text(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel_path) = self.selected_image.clone() else {
            return;
        };
        if self.image_text_loading.contains(&rel_path) {
            self.toast(ToastKind::Info, "Wait for text extraction to finish", cx);
            return;
        }
        if self.image_translate_loading.contains(&rel_path) {
            return;
        }
        if self.ai_running || self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "Another translation job is running",
                cx,
            );
            return;
        }
        let Some(regions) = self.image_text.get(&rel_path).cloned() else {
            return;
        };
        if regions.is_empty() {
            self.toast(ToastKind::Info, "Extract text first", cx);
            return;
        }
        let all_translated = regions.iter().all(|r| {
            !r.translation.as_deref().unwrap_or("").trim().is_empty()
        });
        let indices: Vec<usize> = if all_translated {
            (0..regions.len()).collect()
        } else {
            regions
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.translation.as_deref().unwrap_or("").trim().is_empty()
                })
                .map(|(i, _)| i)
                .collect()
        };
        if indices.is_empty() {
            return;
        }
        let items: Vec<TranslateItem> = indices
            .iter()
            .map(|&i| TranslateItem {
                id: i.to_string(),
                text: regions[i].text.clone(),
                keep: Vec::new(),
                fix: Vec::new(),
            })
            .collect();
        let expected_sources: HashMap<usize, String> = indices
            .iter()
            .map(|&i| (i, regions[i].text.clone()))
            .collect();
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        let glossary_entries: Vec<GlossaryEntry> =
            relevant_entries(&self.glossary, &texts)
                .into_iter()
                .cloned()
                .collect();
        let host = self.settings.url();
        let model = self.settings.model.clone();
        if model.trim().is_empty() {
            self.toast(ToastKind::Error, "Select an Ollama model first", cx);
            return;
        }
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style())
                .to_string();
        let think = self.settings.think;
        let batch_size = self.settings.batch_size.max(1);
        let engine = self.engine_id;
        let prompt = load_prompt_template(engine);
        let game_path = self.game_path.clone();

        self.image_translate_loading.insert(rel_path.clone());
        self.log(format!(
            "Translating {} image text item(s) from {rel_path}",
            items.len()
        ));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::translate::require_vision_model(&host, &model)?;
                        let control = mima_core::TranslateControl::new();
                        let mut translations: Vec<(usize, String)> = Vec::new();
                        let mut failed = 0usize;
                        let opts = mima_core::translate::TranslateOptions {
                            host: &host,
                            model: &model,
                            source_lang: &source_lang,
                            target_lang: &target_lang,
                            instruction: &instruction,
                            glossary: &glossary_entries,
                            engine,
                            prompt_override: prompt.as_deref(),
                            think,
                        };
                        let mut on_batch = |outcome: mima_core::BatchOutcome| {
                            for item in outcome.results {
                                if let Ok(idx) = item.id.parse::<usize>() {
                                    translations.push((idx, item.text));
                                }
                            }
                            failed += outcome.failed_ids.len();
                        };
                        match mima_core::translate_batch(
                            &opts,
                            &items,
                            batch_size,
                            &control,
                            &mut on_batch,
                        ) {
                            Ok(()) => Ok((translations, failed)),
                            Err(e) => Err(e),
                        }
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path != game_path {
                        return;
                    }
                    state.image_translate_loading.remove(&rel_path);
                    match result {
                        Ok((translations, failed)) => {
                            let mut applied = 0usize;
                            if let Some(regions) = state.image_text.get_mut(&rel_path) {
                                for (idx, text) in translations {
                                    if let Some(region) = regions.get_mut(idx) {
                                        if expected_sources
                                            .get(&idx)
                                            .map(|s| s.as_str())
                                            == Some(region.text.as_str())
                                        {
                                            region.translation = Some(text);
                                            applied += 1;
                                        }
                                    }
                                }
                            }
                            if applied > 0 {
                                state.save_images_cache();
                            }
                            let mut msg = format!(
                                "Translated {applied} image text item(s) in {rel_path}"
                            );
                            if failed > 0 {
                                msg.push_str(&format!(" ({failed} failed)"));
                            }
                            state.log(msg);
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            state.log(format!("Image text translation failed: {msg}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image text translation failed: {msg}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn open_area_rename(
        &mut self,
        rel: String,
        include: bool,
        index: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let current = if include {
            self.image_include
                .get(&rel)
                .and_then(|v| v.get(index))
                .map(|m| m.name.clone())
        } else {
            self.image_exclude
                .get(&rel)
                .and_then(|v| v.get(index))
                .map(|m| m.name.clone())
        }
        .unwrap_or_default();
        let value = if current.trim().is_empty() {
            format!(
                "{} area {}",
                if include { "Check" } else { "Hide" },
                index + 1
            )
        } else {
            current
        };
        let focus = cx.focus_handle();
        focus.focus(w);
        self.area_rename = Some(AreaRenameState {
            rel_path: rel,
            include,
            index,
            value,
            focus,
        });
        cx.notify();
    }

    fn commit_area_rename(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.area_rename.take() else {
            return;
        };
        let name = draft.value.trim().to_string();
        let renamed = {
            let target = if draft.include {
                self.image_include.get_mut(&draft.rel_path)
            } else {
                self.image_exclude.get_mut(&draft.rel_path)
            };
            if let Some(mask) = target.and_then(|v| v.get_mut(draft.index)) {
                mask.name = name;
                true
            } else {
                false
            }
        };
        if renamed {
            self.log("Renamed area");
            self.save_images_cache();
        }
        cx.notify();
    }

    /// Open the per-project settings dialog for the current game.
    fn open_project_settings(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(entry) = self.current_project_entry().cloned() else {
            self.toast(ToastKind::Error, "This project is not in the project list yet", cx);
            return;
        };
        let name_focus = cx.focus_handle();
        name_focus.focus(w);
        self.project_settings = Some(ProjectSettingsDraft {
            id: entry.id,
            name: entry.name,
            source_override: entry.source_lang,
            target_override: entry.target_lang,
            style_override: entry.style,
            translate_plugins: entry.translate_plugins,
            tab: ProjectSettingsTab::General,
            name_focus: Some(name_focus),
        });
        cx.notify();
    }

    fn save_project_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.project_settings.take() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.project_settings = Some(draft);
            self.toast(ToastKind::Error, "Project name cannot be empty", cx);
            return;
        }
        let mut reload_path: Option<PathBuf> = None;
        let changed_plugins = self
            .projects
            .iter()
            .find(|p| p.id == draft.id)
            .map(|p| p.translate_plugins != draft.translate_plugins)
            .unwrap_or(false);
        if changed_plugins && self.ai_running {
            self.project_settings = Some(draft);
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before changing plugin extraction",
                cx,
            );
            return;
        }
        if let Some(entry) = self.projects.iter_mut().find(|p| p.id == draft.id) {
            entry.name = name;
            entry.source_lang = draft.source_override;
            entry.target_lang = draft.target_override;
            entry.style = draft.style_override;
            if entry.translate_plugins != draft.translate_plugins {
                entry.translate_plugins = draft.translate_plugins;
                reload_path = Some(PathBuf::from(entry.path.clone()));
            }
        }
        save_projects(&self.projects);
        if let Some(path) = reload_path {
            // Plugin literals are part of the string table, so changing the
            // option requires a fresh extraction.
            let enabled = draft.translate_plugins;
            self.toast(
                ToastKind::Info,
                if enabled {
                    "Plugin translation enabled — re-extracting strings"
                } else {
                    "Plugin translation disabled — re-extracting strings"
                },
                cx,
            );
            self.open_path(path, cx);
        } else {
            self.toast(ToastKind::Info, "Project settings saved", cx);
        }
        cx.notify();
    }

    fn render_area_rename_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (value, focus, focused) = {
            let draft = self.area_rename.as_ref()?;
            (
                draft.value.clone(),
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
            )
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 440.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 120.0_f32.max((win_h - 220.0) / 2.0);
        let backdrop = gpui::div()
            .id("area-rename-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.area_rename = None;
                    cx.notify();
                }),
            );
        let input = gpui::div()
            .id("area-rename-input")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(text_primary()))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.area_rename = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.commit_area_rename(cx);
                        return;
                    }
                    if ctrl && key == "v" {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|i| i.text())
                            .unwrap_or_default();
                        if let Some(draft) = state.area_rename.as_mut() {
                            for c in text.chars() {
                                if !c.is_control() {
                                    draft.value.push(c);
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = state.area_rename.as_mut() {
                        if key == "backspace" {
                            draft.value.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if !c.is_control() {
                                        draft.value.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.area_rename.as_mut() {
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .track_focus(&focus)
            .child(if value.is_empty() {
                "Area name".to_string()
            } else {
                value.clone()
            });
        let panel = gpui::div()
            .id("area-rename-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_primary()))
                    .child("Rename area"),
            )
            .child(input)
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("area-rename-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.area_rename = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("area-rename-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.commit_area_rename(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );
        Some((backdrop, panel))
    }

    fn render_text_style_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (
            fonts,
            font,
            fill,
            outline,
            rotation,
            rotation_auto,
            active_field,
            focus,
            focused,
        ) = {
            let draft = self.text_style_edit.as_ref()?;
            (
                draft.fonts.clone(),
                draft.font.clone(),
                draft.fill.clone(),
                draft.outline.clone(),
                draft.rotation.clone(),
                draft.rotation_auto,
                draft.active_field,
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
            )
        };
        let (rel_now, index_now) = match self.text_style_edit.as_ref() {
            Some(d) => (d.rel_path.clone(), d.index),
            None => return None,
        };
        let (source_text, ai_fill, ai_outline, ai_rotation) = self
            .image_text
            .get(&rel_now)
            .and_then(|regions| regions.get(index_now))
            .map(|r| {
                (
                    r.text.clone(),
                    r.ai_fill_color.clone(),
                    r.ai_outline_color.clone(),
                    r.ai_rotation,
                )
            })
            .unwrap_or_else(|| (String::new(), None, None, None));

        let rotation_value = rotation
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-180.0, 180.0))
            .unwrap_or_else(|| {
                if rotation_auto {
                    ai_rotation.unwrap_or(0.0).clamp(-180.0, 180.0)
                } else {
                    0.0
                }
            });

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 600.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - 660.0) / 2.0);

        let parse_hex = |spec: &str| -> Option<u32> {
            let raw = spec.trim();
            let raw = raw.strip_prefix('#').unwrap_or(raw);
            if raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
                u32::from_str_radix(raw, 16).ok()
            } else {
                None
            }
        };
        let swatch = |raw: &str| -> gpui::Div {
            let t = raw.trim();
            if t.is_empty() {
                return gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("A");
            }
            if t.eq_ignore_ascii_case("none") {
                return gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(text_secondary()))
                    .child("∅");
            }
            match parse_hex(t) {
                Some(hex) => gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(hex)),
                None => gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(red()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(red()))
                    .child("!"),
            }
        };

        let backdrop = gpui::div()
            .id("text-style-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.text_style_edit = None;
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            );

        let fill_input = gpui::div()
            .id("text-style-fill")
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 0 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if fill.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 0;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(swatch(&fill))
            .child(if fill.is_empty() {
                "Auto (pixels / AI hint)".to_string()
            } else {
                fill.clone()
            });

        let outline_input = gpui::div()
            .id("text-style-outline")
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 1 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if outline.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 1;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(swatch(&outline))
            .child(if outline.is_empty() {
                "Auto (or type \"none\")".to_string()
            } else {
                outline.clone()
            });

        let track_bounds_cell = self.rotation_track_bounds.clone();
        let rotation_for_paint = rotation_value;
        let slider_canvas = gpui::canvas(
            move |bounds, _w, _cx| {
                track_bounds_cell.set(Some(bounds));
            },
            move |bounds, _t, w, _cx| {
                let bw: f32 = bounds.size.width.into();
                let bh: f32 = bounds.size.height.into();
                if bw <= 1.0 || bh <= 1.0 {
                    return;
                }
                let origin_x: f32 = bounds.origin.x.into();
                let origin_y: f32 = bounds.origin.y.into();
                let cy = bh / 2.0;
                let track_h = 4.0_f32;
                let track_bg: gpui::Background =
                    gpui::rgba((border_soft() << 8) | 0xff).into();
                let accent_bg: gpui::Background =
                    gpui::rgba((accent() << 8) | 0xff).into();
                let faint_bg: gpui::Background =
                    gpui::rgba((text_faint() << 8) | 0xff).into();
                let track_border = gpui::Hsla::from(rgb(border()));
                let thumb_border = gpui::Hsla::from(rgb(cta_text()));
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(px(origin_x), px(origin_y + cy - track_h / 2.0)),
                        gpui::size(px(bw), px(track_h)),
                    ),
                    corner_radii: gpui::Corners::all(px(track_h / 2.0)),
                    background: track_bg,
                    border_widths: gpui::Edges::all(px(1.0)),
                    border_color: track_border,
                    border_style: gpui::BorderStyle::default(),
                });
                let mid_x = bw / 2.0;
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(px(origin_x + mid_x - 1.0), px(origin_y + cy - 6.0)),
                        gpui::size(px(2.0), px(12.0)),
                    ),
                    corner_radii: gpui::Corners::all(px(1.0)),
                    background: faint_bg,
                    border_widths: gpui::Edges::all(px(0.0)),
                    border_color: track_border,
                    border_style: gpui::BorderStyle::default(),
                });
                let frac = ((rotation_for_paint + 180.0) / 360.0).clamp(0.0, 1.0);
                let thumb_x = frac * bw;
                let bar_x0 = mid_x.min(thumb_x);
                let bar_x1 = mid_x.max(thumb_x);
                if bar_x1 - bar_x0 >= 1.0 {
                    w.paint_quad(gpui::PaintQuad {
                        bounds: gpui::Bounds::new(
                            gpui::point(
                                px(origin_x + bar_x0),
                                px(origin_y + cy - 1.5),
                            ),
                            gpui::size(px(bar_x1 - bar_x0), px(3.0)),
                        ),
                        corner_radii: gpui::Corners::all(px(1.5)),
                        background: accent_bg,
                        border_widths: gpui::Edges::all(px(0.0)),
                        border_color: track_border,
                        border_style: gpui::BorderStyle::default(),
                    });
                }
                let thumb_w = 14.0_f32;
                let thumb_h = 22.0_f32;
                let thumb_left = (thumb_x - thumb_w / 2.0)
                    .clamp(0.0, (bw - thumb_w).max(0.0));
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(
                            px(origin_x + thumb_left),
                            px(origin_y + cy - thumb_h / 2.0),
                        ),
                        gpui::size(px(thumb_w), px(thumb_h)),
                    ),
                    corner_radii: gpui::Corners::all(px(7.0)),
                    background: accent_bg,
                    border_widths: gpui::Edges::all(px(1.5)),
                    border_color: thumb_border,
                    border_style: gpui::BorderStyle::default(),
                });
            },
        );

        let rotation_slider = gpui::div()
            .id("rotation-slider")
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, ev: &gpui::MouseDownEvent, w, cx| {
                    if let Some(bounds) = state.rotation_track_bounds.get() {
                        let left: f32 = bounds.origin.x.into();
                        let width: f32 = bounds.size.width.into();
                        let x: f32 = ev.position.x.into();
                        let value = rotation_from_slider_x(x, left, width);
                        if let Some(draft) = state.text_style_edit.as_mut() {
                            draft.rotation = format_rotation_degrees(value);
                            draft.rotation_auto = false;
                            draft.focus.focus(w);
                        }
                        state.rotation_slider_dragging = true;
                    }
                    cx.notify();
                }),
            )
            .child(
                slider_canvas
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full(),
            );

        let rotation_display = if rotation.is_empty() {
            "0".to_string()
        } else {
            rotation.clone()
        };
        let rotation_input = gpui::div()
            .id("text-style-rotation")
            .flex()
            .items_center()
            .justify_center()
            .w(px(76.))
            .flex_shrink_0()
            .px_2()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 2 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if rotation.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 2;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(rotation_display);

        let mut fonts_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        {
            let auto_active = font.is_none();
            fonts_row = fonts_row.child(
                gpui::div()
                    .id("text-style-font-auto")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if auto_active {
                        rgb(accent())
                    } else {
                        rgb(border())
                    })
                    .bg(if auto_active {
                        rgb(accent())
                    } else {
                        rgb(surface_alt())
                    })
                    .text_xs()
                    .text_color(if auto_active {
                        rgb(cta_text())
                    } else {
                        rgb(text_primary())
                    })
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            if let Some(draft) = state.text_style_edit.as_mut() {
                                draft.font = None;
                                draft.focus.focus(w);
                            }
                            cx.notify();
                        },
                    ))
                    .child("Auto (game bold)"),
            );
        }
        for (fi, name) in fonts.clone().into_iter().enumerate() {
            let active = font.as_deref() == Some(name.as_str());
            let name_for_click = name.clone();
            fonts_row = fonts_row.child(
                gpui::div()
                    .id(("text-style-font", fi))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if active {
                        rgb(accent())
                    } else {
                        rgb(border())
                    })
                    .bg(if active {
                        rgb(accent())
                    } else {
                        rgb(surface_alt())
                    })
                    .text_xs()
                    .text_color(if active {
                        rgb(cta_text())
                    } else {
                        rgb(text_primary())
                    })
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            if let Some(draft) = state.text_style_edit.as_mut() {
                                draft.font = Some(name_for_click.clone());
                                draft.focus.focus(w);
                            }
                            cx.notify();
                        },
                    ))
                    .child(name),
            );
        }

        let mut panel = gpui::div()
            .id("text-style-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .track_focus(&focus)
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.text_style_edit = None;
                        state.rotation_slider_dragging = false;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.commit_text_style_edit(cx);
                        return;
                    }
                    if key == "tab" {
                        if let Some(draft) = state.text_style_edit.as_mut() {
                            draft.active_field = if ev.keystroke.modifiers.shift {
                                (draft.active_field + 2) % 3
                            } else {
                                (draft.active_field + 1) % 3
                            };
                        }
                        cx.notify();
                        return;
                    }
                    if ctrl && key == "v" {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        if let Some(draft) = state.text_style_edit.as_mut() {
                            if draft.active_field == 2 {
                                draft.rotation_auto = false;
                            }
                            let field = draft.active_field;
                            let target = match field {
                                0 => &mut draft.fill,
                                1 => &mut draft.outline,
                                _ => &mut draft.rotation,
                            };
                            for c in text.chars() {
                                if field == 2 {
                                    if c.is_ascii_digit() || c == '-' || c == '.' || c == '+' {
                                        target.push(c);
                                    }
                                } else if c.is_ascii_alphanumeric() || c == '#' {
                                    target.push(c);
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if ctrl && key == "a" {
                        if let Some(draft) = state.text_style_edit.as_mut() {
                            if draft.active_field == 2 {
                                draft.rotation_auto = false;
                            }
                            match draft.active_field {
                                0 => draft.fill.clear(),
                                1 => draft.outline.clear(),
                                _ => draft.rotation.clear(),
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        let field = draft.active_field;
                        if key == "backspace" || (!ctrl && !ev.keystroke.modifiers.alt) {
                            if field == 2 {
                                draft.rotation_auto = false;
                            }
                        }
                        let target = match field {
                            0 => &mut draft.fill,
                            1 => &mut draft.outline,
                            _ => &mut draft.rotation,
                        };
                        if key == "backspace" {
                            target.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if field == 2 {
                                        if c.is_ascii_digit() || c == '-' || c == '.' || c == '+' {
                                            target.push(c);
                                        }
                                    } else if c.is_ascii_alphanumeric() || c == '#' {
                                        target.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Text style"),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .cjk_font_for(&source_text)
                            .child(format!("Region {} · {}", index_now + 1, source_text)),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Font"),
                    )
                    .child(fonts_row),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Fill color (inner)"),
                            )
                            .child(fill_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Outline color (outer)"),
                            )
                            .child(outline_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_secondary()))
                                            .child("Rotation"),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child("-180° to 180° · 0° horizontal"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(rotation_slider)
                                    .child(rotation_input)
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("°"),
                                    ),
                            ),
                    ),
            );
        if ai_fill.is_some() || ai_outline.is_some() || ai_rotation.is_some() {
            let ai_fill_for_click = ai_fill.clone();
            let ai_outline_for_click = ai_outline.clone();
            let ai_rotation_for_click = ai_rotation;
            let hint = format!(
                "AI hint: fill {} · outline {} · rotation {}",
                ai_fill.as_deref().unwrap_or("—"),
                ai_outline.as_deref().unwrap_or("—"),
                ai_rotation
                    .map(|v| format!("{}°", format_rotation_degrees(v)))
                    .unwrap_or_else(|| "—".to_string())
            );
            panel = panel.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(hint),
                    )
                    .child(
                        gpui::div()
                            .id("text-style-use-ai")
                            .px_2()
                            .py_1()
                            .flex_shrink_0()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(border()))
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .text_color(rgb(text_primary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        if let Some(f) = &ai_fill_for_click {
                                            draft.fill = f.clone();
                                        }
                                        if let Some(o) = &ai_outline_for_click {
                                            draft.outline = o.clone();
                                        }
                                        if let Some(r) = ai_rotation_for_click {
                                            draft.rotation = format_rotation_degrees(r);
                                            draft.rotation_auto = false;
                                        }
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Use AI hint"),
                    ),
            );
        }
        let ai_rotation_for_reset = ai_rotation;
        panel = panel
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child(
                        "Auto uses colors from the image pixels then the AI hint. \
                         Rotation: negative = counter-clockwise, positive = clockwise; \
                         Auto uses the AI rotation hint, else 0°. Use #rrggbb, \"none\" \
                         for no outline, or leave colors blank for auto.",
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("text-style-reset")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        draft.font = None;
                                        draft.fill.clear();
                                        draft.outline.clear();
                                        draft.rotation_auto = true;
                                        draft.rotation = format_rotation_degrees(
                                            ai_rotation_for_reset.unwrap_or(0.0),
                                        );
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Reset to auto"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .id("text-style-cancel")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(surface_alt()))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(text_secondary()))
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.text_style_edit = None;
                                            state.rotation_slider_dragging = false;
                                            cx.notify();
                                        },
                                    ))
                                    .child("Cancel"),
                            )
                            .child(
                                gpui::div()
                                    .id("text-style-save")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(cta()))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(cta_text()))
                                    .hover(|s| s.bg(rgb(cta_hover())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.commit_text_style_edit(cx);
                                        },
                                    ))
                                    .child("Save"),
                            ),
                    ),
            );
        Some((backdrop, panel))
    }

    fn render_rotation_drag_layer(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let bounds_cell = self.rotation_track_bounds.clone();
        gpui::div()
            .id("rotation-drag-layer")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|_state: &mut Self, _ev, _w, _cx| {}),
            )
            .on_mouse_move(cx.listener(
                move |state: &mut Self, ev: &gpui::MouseMoveEvent, _w, cx| {
                    let Some(bounds) = bounds_cell.get() else {
                        return;
                    };
                    let left: f32 = bounds.origin.x.into();
                    let width: f32 = bounds.size.width.into();
                    let x: f32 = ev.position.x.into();
                    let value = rotation_from_slider_x(x, left, width);
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.rotation = format_rotation_degrees(value);
                        draft.rotation_auto = false;
                    }
                    cx.notify();
                },
            ))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            )
    }

    fn render_new_project_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (name, path, source, target, style, name_focus) = {
            let draft = self.new_project_dialog.as_ref()?;
            (
                draft.name.clone(),
                draft.path.clone(),
                draft.source_lang.clone(),
                draft.target_lang.clone(),
                draft.style.clone(),
                draft.name_focus.clone(),
            )
        };

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 680.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - 720.0) / 2.0);
        let name_focused = name_focus.is_focused(&*w);

        let backdrop = gpui::div()
            .id("new-project-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.new_project_dialog = None;
                    cx.notify();
                }),
            );

        let name_input = gpui::div()
            .id("new-project-name")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if name_focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if name.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.new_project_dialog = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.create_new_project(cx);
                        return;
                    }
                    if ctrl && key == "v" {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        if let Some(draft) = state.new_project_dialog.as_mut() {
                            for c in text.chars() {
                                if !c.is_control() {
                                    draft.name.push(c);
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        if key == "backspace" {
                            draft.name.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if !c.is_control() {
                                        draft.name.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        draft.name_focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .track_focus(&name_focus)
            .child(if name.is_empty() {
                "Project name".to_string()
            } else {
                name.clone()
            });

        let folder_text = path
            .as_ref()
            .map(|p| short_path(p))
            .unwrap_or_else(|| "No folder selected".into());

        let mut source_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, lang) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .enumerate()
        {
            let selected = source == *lang;
            source_row = source_row.child(
                gpui::div()
                    .id(("new-project-source", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.new_project_dialog.as_mut() {
                                draft.source_lang = (*lang).to_string();
                            }
                            cx.notify();
                        },
                    ))
                    .child(*lang),
            );
        }

        let mut target_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, lang) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .enumerate()
        {
            let selected = target == *lang;
            target_row = target_row.child(
                gpui::div()
                    .id(("new-project-target", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.new_project_dialog.as_mut() {
                                draft.target_lang = (*lang).to_string();
                            }
                            cx.notify();
                        },
                    ))
                    .child(*lang),
            );
        }

        let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, (key, label)) in [
            ("default", "Default"),
            ("faithful", "Faithful"),
            ("natural", "Natural"),
            ("localized", "Localized"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = style == key;
            style_row = style_row.child(
                gpui::div()
                    .id(("new-project-style", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.new_project_dialog.as_mut() {
                                draft.style = key.to_string();
                            }
                            cx.notify();
                        },
                    ))
                    .child(label),
            );
        }

        let mut panel = gpui::div()
            .id("new-project-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .max_h(px((win_h - 80.0).max(320.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("New project"),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Choose a folder and the defaults used for this game."),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Project name"),
                    )
                    .child(name_input),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Game folder"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .px_3()
                                    .py_2()
                                    .bg(rgb(surface_alt()))
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .rounded_md()
                                    .text_sm()
                                    .text_color(rgb(if path.is_some() {
                                        text_primary()
                                    } else {
                                        text_faint()
                                    }))
                                    .child(folder_text),
                            )
                            .child(
                                gpui::div()
                                    .id("new-project-folder")
                                    .px_3()
                                    .py_2()
                                    .bg(rgb(surface_alt()))
                                    .rounded_md()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(accent()))
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.pick_new_project_folder(cx);
                                        },
                                    ))
                                    .child("Choose folder…"),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Source language"),
                    )
                    .child(source_row),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Target language"),
                    )
                    .child(target_row),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Style"),
                    )
                    .child(style_row)
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Default uses the app's style setting. You can change this per project later."),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("new-project-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.new_project_dialog = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("new-project-create")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.create_new_project(cx);
                                },
                            ))
                            .child("Create project"),
                    ),
            );

        // Keep the backdrop under the panel; clicking the panel must not close.
        panel = panel.on_mouse_down(
            gpui::MouseButton::Left,
            |_ev: &gpui::MouseDownEvent, _w, _cx| {},
        );

        Some((backdrop, panel))
    }

    fn render_project_settings_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (
            id,
            name,
            source_override,
            target_override,
            style_override,
            translate_plugins,
            tab,
            name_focus,
        ) = {
            let draft = self.project_settings.as_ref()?;
            (
                draft.id.clone(),
                draft.name.clone(),
                draft.source_override.clone(),
                draft.target_override.clone(),
                draft.style_override.clone(),
                draft.translate_plugins,
                draft.tab,
                draft.name_focus.clone(),
            )
        };
        let app_source = self.settings.source_lang.clone();
        let app_target = self.settings.target_lang.clone();
        let app_style = self.settings.style.clone();
        let entry = self.projects.iter().find(|p| p.id == id).cloned();
        let path = entry
            .as_ref()
            .map(|p| short_path(std::path::Path::new(&p.path)))
            .unwrap_or_else(|| "—".into());
        let engine = entry
            .as_ref()
            .map(|p| p.engine.clone())
            .unwrap_or_else(|| "—".into());

        let applied_files = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
            .map(|dir| mima_core::applied_files(&dir))
            .unwrap_or_default();
        let applied_plugins = applied_files
            .iter()
            .filter(|f| f.trim_start_matches("root:").starts_with("js/plugins"))
            .count();

        let source = source_override
            .clone()
            .unwrap_or_else(|| app_source.clone());
        let target = target_override
            .clone()
            .unwrap_or_else(|| app_target.clone());
        let name_focused = name_focus
            .as_ref()
            .map(|handle| handle.is_focused(&*w))
            .unwrap_or(false);

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 900.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let panel_h = 620.0_f32.min((win_h - 80.0).max(360.0));
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("project-settings-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.project_settings = None;
                    cx.notify();
                }),
            );

        let mut name_input = gpui::div()
            .id("project-settings-name")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if name_focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(text_primary()))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.project_settings = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.save_project_settings(cx);
                        return;
                    }
                    if let Some(draft) = state.project_settings.as_mut() {
                        if key == "backspace" {
                            draft.name.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if !c.is_control() {
                                        draft.name.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.project_settings.as_mut() {
                        if draft.name_focus.is_none() {
                            draft.name_focus = Some(cx.focus_handle());
                        }
                        if let Some(handle) = &draft.name_focus {
                            handle.focus(w);
                        }
                    }
                    cx.notify();
                }),
            )
            .child(name.clone());
        if let Some(handle) = &name_focus {
            name_input = name_input.track_focus(handle);
        }

        let mut tab_nav = gpui::div()
            .id("project-settings-nav")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(170.))
            .flex_shrink_0();
        for (index, (tab_id, icon, label)) in [
            (ProjectSettingsTab::General, "▤", "General"),
            (ProjectSettingsTab::Translation, "⇄", "Translation"),
            (ProjectSettingsTab::Applied, "↺", "Applied files"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = tab == tab_id;
            tab_nav = tab_nav.child(
                gpui::div()
                    .id(("project-settings-tab", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(if selected { rgb(surface_alt()) } else { rgb(surface()) })
                    .border_1()
                    .border_color(if selected { rgb(border()) } else { rgb(surface()) })
                    .text_sm()
                    .font_weight(if selected {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        rgb(text_primary())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.project_settings.as_mut() {
                                draft.tab = tab_id;
                            }
                            cx.notify();
                        },
                    ))
                    .child(icon)
                    .child(label),
            );
        }

        let mut content = gpui::div()
            .id("project-settings-content")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll();

        if tab == ProjectSettingsTab::General {
            content = content.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("PROJECT"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Name"),
                            )
                            .child(name_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Folder"),
                            )
                            .child(gpui::div().flex_1())
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(path),
                            ),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Engine"),
                            )
                            .child(gpui::div().flex_1())
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(engine),
                            ),
                    ),
            );
        } else if tab == ProjectSettingsTab::Translation {
            let mut source_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (index, lang) in [
                "Japanese",
                "Chinese",
                "Korean",
                "English",
                "Russian",
                "Spanish",
                "Portuguese",
                "French",
                "German",
                "Italian",
            ]
            .iter()
            .enumerate()
            {
                let selected = source == *lang;
                let app_default = app_source == *lang;
                let lang = *lang;
                source_row = source_row.child(
                    gpui::div()
                        .id(("project-source", index))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if let Some(draft) = state.project_settings.as_mut() {
                                    draft.source_override = if app_default {
                                        None
                                    } else {
                                        Some(lang.to_string())
                                    };
                                }
                                cx.notify();
                            },
                        ))
                        .child(lang),
                );
            }

            let mut target_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (index, lang) in [
                "Japanese",
                "Chinese",
                "Korean",
                "English",
                "Russian",
                "Spanish",
                "Portuguese",
                "French",
                "German",
                "Italian",
            ]
            .iter()
            .enumerate()
            {
                let selected = target == *lang;
                let app_default = app_target == *lang;
                let lang = *lang;
                target_row = target_row.child(
                    gpui::div()
                        .id(("project-target", index))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if let Some(draft) = state.project_settings.as_mut() {
                                    draft.target_override = if app_default {
                                        None
                                    } else {
                                        Some(lang.to_string())
                                    };
                                }
                                cx.notify();
                            },
                        ))
                        .child(lang),
                );
            }

            let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (index, (key, label)) in [
                ("default", "Default"),
                ("faithful", "Faithful"),
                ("natural", "Natural"),
                ("localized", "Localized"),
            ]
            .iter()
            .copied()
            .enumerate()
            {
                let selected = match &style_override {
                    Some(value) => value == key,
                    None => key == "default",
                };
                style_row = style_row.child(
                    gpui::div()
                        .id(("project-style", index))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if let Some(draft) = state.project_settings.as_mut() {
                                    draft.style_override = if key == "default" {
                                        None
                                    } else {
                                        Some(key.to_string())
                                    };
                                }
                                cx.notify();
                            },
                        ))
                        .child(label),
                );
            }

            content = content.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("TRANSLATION"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Source language"),
                            )
                            .child(source_row),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Target language"),
                            )
                            .child(target_row),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Style"),
                            )
                            .child(style_row),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_secondary()))
                                            .child("Translate plugin scripts"),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child(
                                                "Also translate hardcoded strings in js/plugins/*.js. \
                                                 Off by default; toggling re-extracts the string list.",
                                            ),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .id("project-translate-plugins")
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .bg(if translate_plugins {
                                        rgb(accent())
                                    } else {
                                        rgb(surface_alt())
                                    })
                                    .text_color(if translate_plugins {
                                        rgb(cta_text())
                                    } else {
                                        rgb(text_secondary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            if let Some(draft) = state.project_settings.as_mut() {
                                                draft.translate_plugins =
                                                    !draft.translate_plugins;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .child(if translate_plugins { "On" } else { "Off" }),
                            ),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!(
                                "App defaults: {app_source} → {app_target} · {app_style} style. Selecting a different value overrides it for this project."
                            )),
                    )
                    .child(
                        gpui::div()
                            .id("project-use-defaults")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    if let Some(draft) = state.project_settings.as_mut() {
                                        draft.source_override = None;
                                        draft.target_override = None;
                                        draft.style_override = None;
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Use app defaults for all"),
                    ),
            );
        } else {
            let mut card = gpui::div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("APPLIED FILES"),
                )
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(
                            "Restore one file to its original text while keeping the others \
                             applied. Translations stay saved in Mima.",
                        ),
                );

            if applied_files.is_empty() {
                card = card.child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("No applied translations. Apply from the editor first."),
                );
            } else {
                if applied_plugins > 0 {
                    card = card.child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!(
                                "{applied_plugins} plugin script(s) backed up."
                            )),
                    );
                }
                card = card.child(
                    gpui::div()
                        .id("undo-all-applied")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_primary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                state.undo_translations(cx);
                                cx.notify();
                            },
                        ))
                        .child("↺ Undo all"),
                );

                let mut list = gpui::div().flex().flex_col().gap_1();
                for (index, file) in applied_files.iter().enumerate() {
                    let display = file
                        .strip_prefix("root:")
                        .unwrap_or(file.as_str())
                        .to_string();
                    let is_plugin = display.starts_with("js/plugins");
                    let file_for_click = file.clone();
                    let mut row = gpui::div()
                        .id(("applied-file", index))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .bg(rgb(surface_alt()))
                        .rounded_md()
                        .child(
                            gpui::div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(display),
                        );
                    if is_plugin {
                        row = row.child(
                            gpui::div()
                                .px_2()
                                .py(px(1.))
                                .rounded_sm()
                                .bg(rgb(surface()))
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child("plugin"),
                        );
                    }
                    row = row.child(
                        gpui::div()
                            .id(("undo-applied-file", index))
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface()))
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.undo_applied_file(file_for_click.clone(), cx);
                                },
                            ))
                            .child("↺ Undo"),
                    );
                    list = list.child(row);
                }
                card = card.child(list);
            }

            content = content.child(card);
        }

        let mut panel = gpui::div()
            .id("project-settings-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .h(px(panel_h))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Project settings"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child(entry.as_ref().map(|p| p.name.clone()).unwrap_or_default()),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .gap_5()
                    .flex_1()
                    .min_h_0()
                    .child(tab_nav)
                    .child(content),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("project-settings-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.project_settings = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("project-settings-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.save_project_settings(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );

        panel = panel.on_mouse_down(
            gpui::MouseButton::Left,
            |_ev: &gpui::MouseDownEvent, _w, _cx| {},
        );

        Some((backdrop, panel))
    }

    /// Repaint once per second while translating so elapsed/ETA stay live.
    /// Also notice strings written by the embedded MCP server.
    fn start_ui_tick(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        // Pick up projects created by the embedded MCP server
                        // (or another Mima instance) without a restart.
                        let projects_mtime = projects_file()
                            .and_then(|f| {
                                std::fs::metadata(f).and_then(|m| m.modified()).ok()
                            });
                        if projects_mtime != state.projects_mtime {
                            state.projects_mtime = projects_mtime;
                            let disk = load_projects();
                            if !disk.is_empty() {
                                state.projects = disk;
                                cx.notify();
                            }
                        }
                        // Track MCP-started translation jobs so the editor
                        // header can show live progress and a cancel button.
                        let external = state.external_translation_running();
                        let had_external = state.mcp_external_running;
                        state.mcp_external_running = external;
                        let current_id = state.current_project_id();
                        let job = if state.ai_running {
                            None
                        } else {
                            mima_mcp::jobs::status(None)
                                .ok()
                                .and_then(|v| McpJobView::from_status(&v))
                                .filter(|j| Some(&j.project_id) == current_id.as_ref())
                        };
                        let had_job = state.mcp_job.is_some();
                        state.mcp_job = job;
                        if external || had_external || state.mcp_job.is_some() || had_job {
                            cx.notify();
                        }
                        if state.ai_running {
                            cx.notify();
                            return;
                        }
                        if state.editing.is_some() {
                            return;
                        }
                        let Some(id) = state.current_project_id() else {
                            return;
                        };
                        let Some(cache) = state.cache_path(&id) else {
                            return;
                        };
                        let mtime = std::fs::metadata(&cache)
                            .and_then(|m| m.modified())
                            .ok();
                        if state.cache_mtime.is_none() {
                            state.cache_mtime = mtime;
                            return;
                        }
                        if mima_core::translation_lock_active(&cache) {
                            return;
                        }
                        if mtime.is_some() && mtime != state.cache_mtime {
                            state.reload_cached_table(cx);
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn finish_translation(&mut self, err: Option<anyhow::Error>, cx: &mut gpui::Context<Self>) {
        let cancelled = self
            .ai_control
            .as_ref()
            .map(|c| c.is_cancelled())
            .unwrap_or(false);
        self.ai_running = false;
        self.ai_paused = false;
        self.ai_control = None;
        self.translation_lock = None;
        self.ai_started = None;
        self.ai_finish_at = None;
        self.ai_paused_at = None;
        self.ai_paused_total = std::time::Duration::ZERO;
        let done = self.ai_done;
        let total = self.ai_total;
        let missing = total.saturating_sub(done);
        self.log(format!("AI: translated {done}/{total} strings"));
        self.record_project();
        self.save_project_cache();
        if !self.search_query.is_empty() {
            self.run_search();
        }
        if self.project_running {
            let file_name = self
                .selected_file
                .clone()
                .map(|f| {
                    f.strip_suffix(".json")
                        .unwrap_or(f.as_str())
                        .to_string()
                })
                .unwrap_or_else(|| "File".into());
            if cancelled {
                self.project_running = false;
                self.project_queue.clear();
                self.toast(ToastKind::Info, "Project translation cancelled", cx);
            } else {
                if let Some(e) = &err {
                    self.toast(ToastKind::Error, format!("{file_name}: {e}"), cx);
                }
                let msg = if missing > 0 {
                    format!("{file_name} translated {done}/{total} — {missing} failed")
                } else {
                    format!("{file_name} translated {done}/{total}")
                };
                self.toast(ToastKind::Info, msg, cx);
                self.translate_next_file(cx);
            }
        } else if cancelled {
            self.toast(
                ToastKind::Info,
                format!("Translation cancelled — {done}/{total} saved"),
                cx,
            );
        } else if let Some(e) = err {
            if e.downcast_ref::<mima_core::translate::OllamaUnreachable>()
                .is_some()
            {
                self.ollama_ok = Some(false);
                self.toast(
                    ToastKind::Error,
                    "Ollama stopped responding — start it with `ollama serve`, then try again",
                    cx,
                );
            } else {
                self.toast(ToastKind::Error, format!("Translation failed: {e}"), cx);
            }
        } else if done == 0 && total > 0 {
            self.toast(
                ToastKind::Error,
                "Translation produced no usable result — check the model and log",
                cx,
            );
        } else if missing > 0 {
            self.toast(
                ToastKind::Info,
                format!("Translated {done} of {total} ({missing} failed — run again to retry)"),
                cx,
            );
        }
        cx.notify();
    }

    fn visible_strings(&self) -> Vec<usize> {
        if !self.search_hits.is_empty() {
            if let Some(file) = &self.selected_file {
                if let Some((_, indices)) = self
                    .search_hits
                    .iter()
                    .find(|(name, _)| name == file)
                {
                    return indices.clone();
                }
            }
            return self
                .search_hits
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .collect();
        }
        if let (Some(table), Some(file)) = (&self.table, &self.selected_file) {
            if let Some(indices) = self.groups.get(file) {
                return indices.clone();
            }
            return (0..table.strings.len()).collect();
        }
        Vec::new()
    }
}

// ─── Config (~/.config/Lynnux/Mima) ──────────────────────────────────────

fn config_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let dir = PathBuf::from(home).join(".config/Lynnux/Mima");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn projects_file() -> Option<PathBuf> {
    Some(config_dir()?.join("projects.json"))
}

fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.json"))
}

// ─── MCP server ──────────────────────────────────────────────────────────

const DEFAULT_MCP_PORT: u16 = 11205;

fn mcp_endpoint(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// Start the MCP server on the app's lifetime. A port already in
/// use is treated as "already listening" only when it answers the Mima health
/// check (another Mima window or the standalone CLI).
fn start_mcp_server(port: u16) -> (McpStatus, Option<mima_mcp::ServerHandle>) {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    match mima_mcp::spawn(addr) {
        Ok(handle) => (McpStatus::Listening, Some(handle)),
        Err(e) => {
            let in_use = e
                .downcast_ref::<std::io::Error>()
                .map(|io| io.kind() == std::io::ErrorKind::AddrInUse)
                .unwrap_or(false);
            if in_use && mcp_health_ok(port) {
                (McpStatus::Listening, None)
            } else if in_use {
                (
                    McpStatus::Error(format!("port {port} is already in use")),
                    None,
                )
            } else {
                (McpStatus::Error(e.to_string()), None)
            }
        }
    }
}

fn mcp_health_ok(port: u16) -> bool {
    use std::io::{Read as _, Write as _};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(
        &addr,
        std::time::Duration::from_millis(250),
    ) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(400)));
    let request = b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).is_err() {
        return false;
    }
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response.contains("\"status\":\"ok\"")
}

fn pretty_json(value: serde_json::Value) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

fn opencode_mcp_command(port: u16) -> String {
    format!("opencode mcp add Mima --url {}", mcp_endpoint(port))
}

fn claude_mcp_command(port: u16) -> String {
    format!(
        "claude mcp add --transport http mima {} --scope user",
        mcp_endpoint(port)
    )
}

fn antigravity_mcp_config(port: u16) -> String {
    pretty_json(serde_json::json!({
        "mcpServers": {
            "mima": {
                "serverUrl": mcp_endpoint(port)
            }
        }
    }))
}

fn codex_mcp_config(port: u16) -> String {
    format!("[mcp_servers.mima]\nurl = \"{}\"\n", mcp_endpoint(port))
}

fn generic_mcp_config(port: u16) -> String {
    pretty_json(serde_json::json!({
        "mcpServers": {
            "mima": {
                "type": "http",
                "url": mcp_endpoint(port)
            }
        }
    }))
}

fn load_projects() -> Vec<ProjectEntry> {
    let mut list: Vec<ProjectEntry> = Vec::new();

    // New location first; migrate from the old ~/.config/mima if present.
    if let Some(file) = projects_file() {
        if let Ok(s) = std::fs::read_to_string(&file) {
            if let Ok(parsed) = serde_json::from_str::<Vec<ProjectEntry>>(&s) {
                list = parsed;
            }
        }
    }
    if list.is_empty() {
        if let Ok(s) = std::fs::read_to_string(
            std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config/mima/projects.json"))
                .unwrap_or_default(),
        ) {
            if let Ok(parsed) = serde_json::from_str::<Vec<ProjectEntry>>(&s) {
                list = parsed;
            }
        }
    }

    // Older entries have no id yet — mint one per project.
    let mut changed = false;
    for p in &mut list {
        if p.id.is_empty() {
            p.id = new_project_id();
            changed = true;
        }
    }
    if changed {
        save_projects(&list);
    }
    list
}

/// Remove one entry from the persisted project index (matched by id or path).
fn remove_project_from_disk(id: &str, path: &str) {
    let Some(file) = projects_file() else { return };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let Ok(mut list) = serde_json::from_str::<Vec<ProjectEntry>>(&text) else {
        return;
    };
    let before = list.len();
    list.retain(|p| p.id != id && p.path != path);
    if list.len() == before {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

fn save_projects(projects: &[ProjectEntry]) {
    let Some(file) = projects_file() else { return };
    // Merge with what's already on disk so concurrent instances never drop
    // each other's projects (which used to mint new ids and orphan caches).
    let mut merged: Vec<ProjectEntry> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<ProjectEntry>>(&s).ok())
        .unwrap_or_default();
    for p in projects {
        match merged.iter_mut().find(|e| e.path == p.path) {
            Some(existing) => *existing = p.clone(),
            None => merged.push(p.clone()),
        }
    }
    if let Ok(json) = serde_json::to_string_pretty(&merged) {
        // Atomic write: a full disk must never leave a truncated index.
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

fn load_settings() -> Settings {
    let Some(file) = settings_file() else { return Settings::default() };
    let mut settings: Settings = std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    // Normalize legacy hosts that embedded the port ("http://127.0.0.1:11434").
    if let Some(idx) = settings.ollama_host.rfind(':') {
        if let Ok(port) = settings.ollama_host[idx + 1..].parse::<u16>() {
            settings.ollama_port = port;
            settings.ollama_host.truncate(idx);
        }
    }
    settings
}

fn save_settings(settings: &Settings) {
    if let Some(file) = settings_file() {
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let tmp = file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        }
    }
}

// ─── Scrollbars ──────────────────────────────────────────────────────────

/// Geometry of a virtualized list's scrollbar, if it scrolls.
#[derive(Clone, Copy)]
struct ScrollGeom {
    /// Thumb top inside the track.
    top: f32,
    /// Thumb length.
    len: f32,
    /// Viewport length (track length).
    track: f32,
    /// Scroll position from the top, positive.
    offset: f32,
    /// Maximum scroll position.
    max: f32,
}

fn scrollbar_geom(handle: &gpui::UniformListScrollHandle) -> Option<ScrollGeom> {
    let st = handle.0.borrow();
    let last = st.last_item_size?;
    let track: f32 = last.item.height.into();
    let content: f32 = last.contents.height.into();
    if track <= 1.0 || content <= track + 1.0 {
        return None;
    }
    let offset: f32 = (-st.base_handle.offset().y).into();
    let max = (content - track).max(1.0);
    let frac = (offset / max).clamp(0.0, 1.0);
    let len = ((track / content) * track).clamp(24.0, track);
    let top = frac * (track - len);
    Some(ScrollGeom {
        top,
        len,
        track,
        offset,
        max,
    })
}

/// Drag-and-click scrollbar: grabbing the thumb follows the pointer, clicking
/// the track jumps there and keeps dragging from the new position.
fn scrollbar_overlay(
    geom: ScrollGeom,
    handle: gpui::UniformListScrollHandle,
    target: ScrollTarget,
    weak: gpui::WeakEntity<AppState>,
    dragging: bool,
) -> gpui::Stateful<gpui::Div> {
    let inner_track = (geom.track - 4.0).max(1.0);
    let thumb_top = geom.top.min((inner_track - geom.len).max(0.0));
    let handle_for_event = handle.clone();
    let thumb_w = if dragging { 6.0 } else { 4.0 };
    gpui::div()
        .id(("scrollbar", target as usize))
        .absolute()
        .top(px(2.))
        .right(px(0.))
        .w(px(10.))
        .h(px(inner_track))
        .rounded_full()
        .hover(|s| s.bg(rgb(surface_alt())))
        .child(
            gpui::div()
                .absolute()
                .top(px(0.))
                .right(px(3.))
                .w(px(4.))
                .h(px(inner_track))
                .bg(rgb(border_soft()))
                .rounded_full(),
        )
        .child(
            gpui::div()
                .absolute()
                .top(px(thumb_top))
                .right(px(3.))
                .w(px(thumb_w))
                .h(px(geom.len))
                .bg(if dragging {
                    rgb(accent())
                } else {
                    rgb(text_faint())
                })
                .rounded_full()
                .hover(|s| s.w(px(6.)).right(px(2.)).bg(rgb(text_secondary()))),
        )
        .on_mouse_down(
            gpui::MouseButton::Left,
            move |ev: &gpui::MouseDownEvent, _w, cx: &mut gpui::App| {
                let Some(geom) = scrollbar_geom(&handle_for_event) else {
                    return;
                };
                let Some(entity) = weak.upgrade() else { return };
                let y: f32 = ev.position.y.into();
                let track_top: f32 = handle_for_event
                    .0
                    .borrow()
                    .base_handle
                    .bounds()
                    .top()
                    .into();
                let inner = (geom.track - 4.0).max(1.0);
                let thumb_top = geom.top.min((inner - geom.len).max(0.0));
                let travel = (inner - geom.len).max(1.0);
                let local = y - track_top - 2.0;

                let start_pos =
                    if local >= thumb_top - 2.0 && local <= thumb_top + geom.len + 2.0 {
                        geom.offset
                    } else {
                        // Jump so the clicked point becomes the thumb centre.
                        let frac = ((local - geom.len * 0.5) / travel).clamp(0.0, 1.0);
                        frac * geom.max
                    };
                handle_for_event.0.borrow().base_handle.set_offset(gpui::Point::new(
                    px(0.),
                    px(-start_pos),
                ));
                let _ = entity.update(cx, |state: &mut AppState, cx| {
                    state.scroll_drag = Some(ScrollDrag {
                        target,
                        start_y: y,
                        start_pos,
                        max: geom.max,
                        travel,
                    });
                    cx.notify();
                });
            },
        )
}

// ─── Context menu helpers ────────────────────────────────────────────────

fn menu_item(
    id: (&'static str, usize),
    label: &str,
    enabled: bool,
    handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    gpui::div()
        .id(id)
        .px_3()
        .py_2()
        .truncate()
        .text_sm()
        .text_color(if enabled { rgb(text_primary()) } else { rgb(text_faint()) })
        .hover(move |s| if enabled { s.bg(rgb(surface_alt())) } else { s })
        .child(label.to_string())
        .on_click(move |ev, w, cx| {
            if enabled {
                handler(ev, w, cx);
            }
        })
}

fn with_submenu_hover(
    item: gpui::Stateful<gpui::Div>,
    weak: gpui::WeakEntity<AppState>,
) -> gpui::Stateful<gpui::Div> {
    item.on_hover(move |hovered: &bool, _w, cx: &mut gpui::App| {
        if !*hovered {
            return;
        }
        let weak = weak.clone();
        cx.spawn(move |cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(450))
                    .await;
                let _ = weak.update(&mut cx, |state: &mut AppState, cx| {
                    if state.menu.is_some() {
                        if let Some(menu) = state.menu.as_mut() {
                            menu.submenu_open = true;
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    })
}

fn menu_divider() -> gpui::Div {
    gpui::div().h(px(1.)).my_1().bg(rgb(border()))
}

// ─── Background loader ───────────────────────────────────────────────────

/// Find the actual game root inside a picked folder: RPG Maker games keep
/// their data in `data/`, sometimes under `Game/` or `www/`. Returns the
/// folder that contains `data/System.json` if one of the candidates works.
fn resolve_game_root(p: &std::path::Path) -> PathBuf {
    // Ren'Py: allow selecting the game root or its inner `game/` folder.
    if p.join("game").is_dir() {
        return p.to_path_buf();
    }
    if p.file_name().map(|n| n == "game").unwrap_or(false) {
        if let Some(parent) = p.parent() {
            if parent.join("renpy").is_dir() || parent.join("lib").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    let candidates = [
        p.to_path_buf(),
        p.join("Game"),
        p.join("www"),
        p.join("www").join("Game"),
    ];
    for c in candidates {
        if c.join("data").join("System.json").is_file() {
            return c;
        }
    }
    p.to_path_buf()
}

fn prompts_dir() -> Option<PathBuf> {
    let dir = config_dir()?.join("prompts");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Seed the editable prompt files on first run so users can tweak them.
fn ensure_prompt_files() {
    if let Some(dir) = prompts_dir() {
        let rpgm = dir.join("rpgmaker.txt");
        if !rpgm.exists() {
            let _ = std::fs::write(&rpgm, mima_core::translate::DEFAULT_RPGM_PROMPT);
        }
        let generic = dir.join("generic.txt");
        if !generic.exists() {
            let _ = std::fs::write(&generic, mima_core::translate::DEFAULT_GENERIC_PROMPT);
        }
        let kirikiri = dir.join("kirikiri.txt");
        if !kirikiri.exists() {
            let _ = std::fs::write(&kirikiri, mima_core::translate::DEFAULT_KIRIKIRI_PROMPT);
        }
        let renpy = dir.join("renpy.txt");
        if !renpy.exists() {
            let _ = std::fs::write(&renpy, mima_core::translate::DEFAULT_RENPY_PROMPT);
        }
    }
}

/// The user-editable prompt template for an engine, if the file exists.
fn load_prompt_template(engine: EngineId) -> Option<String> {
    let name = match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => "rpgmaker.txt",
        EngineId::Kirikiri => "kirikiri.txt",
        EngineId::RenPy => "renpy.txt",
        EngineId::Unsupported => "generic.txt",
    };
    prompts_dir()
        .map(|d| d.join(name))
        .filter(|p| p.exists())
        .and_then(|p| std::fs::read_to_string(p).ok())
}

/// Keep only supported extraction groups (standard data files + bookshelf).
fn prune_unsupported(table: &mut mima_core::StringTable) {
    table.strings.retain(|s| {
        let file = s.key.split('#').next().unwrap_or("");
        // Any data/*.json is appliable: typed keys and generic JSON-pointer
        // keys are both handled by the applier. Extra text files and plugin
        // parameters live outside data/.
        (file.ends_with(".json") && !file.contains('/'))
            || file.starts_with("bookshelf/")
            || file == "js/plugins.js"
            || file.starts_with("js/plugins/")
            || file.contains(".xp3/")
            || file.ends_with(".ks")
            || (file.starts_with("renpy/") && file.ends_with(".rpy"))
    });
}

fn cache_file_for(root: &std::path::Path) -> Option<PathBuf> {
    Some(config_dir()?.join("cache").join(cache_key(root)))
}

/// Look up a project id by path directly from projects.json (covers stale
/// in-memory lists when several instances are open).
fn project_id_on_disk(path: &str) -> Option<String> {
    let file = projects_file()?;
    let text = std::fs::read_to_string(file).ok()?;
    let list: Vec<ProjectEntry> = serde_json::from_str(&text).ok()?;
    list.into_iter()
        .find(|e| e.path == path)
        .map(|e| e.id)
        .filter(|id| !id.is_empty())
}

/// CUID-like unique id for a project: time prefix + 64 random bits (hex).
fn new_project_id() -> String {
    use std::io::Read as _;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut bytes = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    }
    let rand_part: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("m{millis:x}{rand_part}")
}

/// Directory for one project's cache files.
fn cache_dir_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    match location {
        CacheLocation::Project => game_path.map(|path| PathBuf::from(path).join(".mima")),
        CacheLocation::Config => Some(
            config_dir()?
                .join("cache")
                .join("projects")
                .join(id),
        ),
    }
}

fn cache_path_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("strings.jsonl"))
}

fn glossary_path_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("glossary.json"))
}

fn backup_dir_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("backup"))
}

/// Return the preferred cache path, copying an existing cache from the other
/// location once so switching storage does not make a project look empty.
fn prepare_cache_path(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = cache_path_for(id, game_path, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = cache_path_for(id, game_path, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

fn prepare_glossary_path(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = glossary_path_for(id, game_path, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = glossary_path_for(id, game_path, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

/// Backups stay where they were written so Undo keeps working after a switch.
fn existing_backup_dir(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = backup_dir_for(id, game_path, location)?;
    if preferred.exists() {
        return Some(preferred);
    }
    let alternate = backup_dir_for(id, game_path, location.other())?;
    if alternate.exists() {
        return Some(alternate);
    }
    Some(preferred)
}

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
                    state.settings.cache_target(),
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
                    "no supported game found in {} (RPG Maker MV/MZ data/System.json, KiriKiri *.xp3, or Ren'Py game/ scripts)",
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
                _ => extract_rpgm_opts(
                    &root,
                    ExtractOptions {
                        translate_plugins,
                    },
                ),
            };
            match extracted {
                Ok(mut table) => {
                    if let Some(prev) = previous.take() {
                        merge_previous(&mut table, &prev);
                    }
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
                        existing.strings = table.strings.len();
                        existing.translated = translated;
                    }
                    None => state.projects.push(ProjectEntry {
                        id,
                        name,
                        path: path_str.clone(),
                        engine: label.clone(),
                        strings: table.strings.len(),
                        translated,
                        source_lang: None,
                        target_lang: None,
                        style: None,
                        translate_plugins: false,
                    }),
                }
                save_projects(&state.projects);

                state.glossary = state.glossary_path(&project_id)
                    .and_then(|p| load_glossary(&p).ok())
                    .unwrap_or_default();

                state.game_path = Some(path_str);
                state.engine_label = label;
                state.translations_applied = applied;
                state.engine_id = match state.engine_label.as_str() {
                    "RPG Maker MZ" => EngineId::RpgMakerMz,
                    "RPG Maker MV" => EngineId::RpgMakerMv,
                    "KiriKiri" => EngineId::Kirikiri,
                    "Ren'Py" => EngineId::RenPy,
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
                state.image_text_loading.clear();
                state.image_text_errors.clear();
                state.image_translate_loading.clear();
                state.image_show_ai_view = false;
                state.image_zoom = 1.0;
                state.image_pan = (0.0, 0.0);
                state.image_pan_drag = None;
                state.image_ai_preview_path = None;
                state.image_apply_busy = None;
                state.area_rename = None;
                state.text_style_edit = None;
                state.rotation_slider_dragging = false;
                state.selected_ocr_item = None;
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

impl AppState {
    fn render_images_sidebar(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let mut out = gpui::div().flex().flex_col().flex_1().min_h_0().w_full();

        let header_title = if self.image_loading {
            "IMAGES · scanning…".to_string()
        } else {
            format!("IMAGES · {} files", self.image_count)
        };
        out = out.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child(header_title),
                )
                .child(
                    gpui::div()
                        .id("images-refresh")
                        .px_1()
                        .rounded_sm()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .hover(|s| {
                            s.bg(rgb(surface_alt()))
                                .text_color(rgb(text_primary()))
                        })
                        .on_click(cx.listener(
                            |state: &mut Self,
                             _ev: &gpui::ClickEvent,
                             _w,
                             cx| {
                                state.rescan_images(cx);
                            },
                        ))
                        .child("↻"),
                ),
        );

        if self.image_loading {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Scanning image files…"),
            );
            return out;
        }
        if self.image_rows.is_empty() {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No images found"),
            );
            return out;
        }

        let rows = std::sync::Arc::new(self.image_rows.clone());
        let weak = cx.entity().downgrade();
        let list = gpui::uniform_list(
                "image-tree-list",
                rows.len(),
                move |range, _w, cx: &mut App| {
                    let rows = rows.clone();
                    let weak = weak.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);
                    range
                        .map(|fi| {
                            let row = &rows[fi];
                            let selected = !row.is_dir
                                && state.selected_image.as_deref() == Some(row.path.as_str());
                            let expanded =
                                row.is_dir && state.image_expanded.contains(&row.path);
                            let (bg, tc) = if selected {
                                (rgb(surface_alt()), rgb(text_primary()))
                            } else {
                                (rgb(surface()), rgb(text_secondary()))
                            };
                            let display_name = display_image_name(&row.name);
                            let right = if row.is_dir {
                                row.count.to_string()
                            } else {
                                format_file_size(row.size)
                            };
                            let click_entity = weak.clone();
                            let path = row.path.clone();
                            let is_dir = row.is_dir;
                            gpui::div()
                                .id(("img-row", fi))
                                .flex()
                                .items_center()
                                .h(px(30.))
                                .w_full()
                                .min_w_0()
                                .px_2()
                                .gap_1()
                                .bg(bg)
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(
                                    move |_ev: &gpui::ClickEvent,
                                          w: &mut gpui::Window,
                                          cx: &mut App| {
                                        let _ = click_entity.update(
                                            cx,
                                            |state: &mut AppState,
                                             cx: &mut gpui::Context<AppState>| {
                                                if state.menu.is_some() {
                                                    return;
                                                }
                                                state.image_view_focus.focus(w);
                                                if is_dir {
                                                    state.toggle_image_dir(path.clone(), cx);
                                                } else {
                                                    state.select_image(path.clone(), cx);
                                                }
                                            },
                                        );
                                    },
                                )
                                .child(
                                    gpui::div()
                                        .w(px(row.depth as f32 * 14.0))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    gpui::div()
                                        .w(px(12.))
                                        .flex()
                                        .justify_center()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(if row.is_dir {
                                            if expanded {
                                                "▾"
                                            } else {
                                                "▸"
                                            }
                                        } else {
                                            ""
                                        }),
                                )
                                .child(
                                    gpui::div()
                                        .w(px(18.))
                                        .flex()
                                        .justify_center()
                                        .text_sm()
                                        .child(if row.is_dir { "📁" } else { "🖼" }),
                                )
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .cjk_font_for(&display_name)
                                        .text_color(tc)
                                        .child(display_name),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(right),
                                )
                        })
                        .collect()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(self.image_scroll.clone());

        let mut wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
        if let Some(geom) = scrollbar_geom(&self.image_scroll) {
            wrap = wrap.child(scrollbar_overlay(
                geom,
                self.image_scroll.clone(),
                ScrollTarget::Images,
                cx.entity().downgrade(),
                self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Images),
            ));
        }
        out.child(wrap)
    }

    fn render_images_panel(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let panel = gpui::div()
            .id("images-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();

        let selected = self.selected_image.clone();
        let selected_loading = selected
            .as_ref()
            .map(|p| self.image_text_loading.contains(p))
            .unwrap_or(false);
        let selected_has_text = selected
            .as_ref()
            .map(|p| self.image_text.contains_key(p))
            .unwrap_or(false);
        let selected_excludes = selected
            .as_ref()
            .and_then(|p| self.image_exclude.get(p))
            .map(|v| v.len())
            .unwrap_or(0);
        let ai_view_active = self.image_show_ai_view && selected_excludes > 0;

        let (title, subtitle) = if let Some(rel) = &selected {
            let name = rel.rsplit('/').next().unwrap_or(rel.as_str());
            (display_image_name(name), rel.clone())
        } else {
            (
                "Images".to_string(),
                "Select an image from the tree to preview it".to_string(),
            )
        };
        let mut header = gpui::div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()))
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .truncate()
                            .cjk_font_for(&title)
                            .child(title.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .truncate()
                            .cjk_font_for(&subtitle)
                            .child(subtitle.clone()),
                    ),
            );

        let ready_info = self
            .image_preview
            .as_ref()
            .filter(|preview| Some(preview.rel_path.as_str()) == selected.as_deref())
            .and_then(|preview| match &preview.state {
                ImagePreviewStatus::Ready(info) => Some(info),
                _ => None,
            });

        if selected.is_some() && ready_info.is_some() {
            let btn_color = if selected_loading {
                rgb(text_faint())
            } else {
                rgb(text_primary())
            };
            header = header.child(
                gpui::div()
                    .id("detect-image-text-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(btn_color)
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.extract_selected_image_text(cx);
                        },
                    ))
                    .child(if selected_loading {
                        "⏳ Detecting…"
                    } else if selected_has_text {
                        "↻ Re-detect"
                    } else {
                        "🔍 Extract text"
                    }),
            );
        }

        if let Some(info) = ready_info {
            if ai_view_active {
                header = header.child(image_info_badge("👁 AI view".to_string()));
            }
            header = header.child(image_info_badge(info.format.clone()));
            if let (Some(w), Some(h)) = (info.width, info.height) {
                header = header.child(image_info_badge(format!("{w} × {h}")));
            }
            header = header.child(image_info_badge(format_file_size(info.size)));
            header = header.child(image_info_badge(if info.encrypted {
                "🔒 RPG Maker encrypted".to_string()
            } else {
                "Plain image".to_string()
            }));
        }

        let mut body = gpui::div().flex().flex_1().min_h_0().w_full();
        if self.image_loading {
            body = body.child(image_empty_state(
                "🖼",
                "Scanning images…",
                "Reading the game's img folder",
            ));
        } else if selected.is_none() {
            let subtitle = if self.image_count > 0 {
                format!("{} image files in this project", self.image_count)
            } else {
                "No images found under img/".to_string()
            };
            body = body.child(image_empty_state(
                "🖼",
                "Select an image to preview",
                &subtitle,
            ));
        } else {
            match self.image_preview.as_ref().map(|preview| &preview.state) {
                Some(ImagePreviewStatus::Loading) => {
                    body = body.child(image_empty_state("🖼", "Loading preview…", ""));
                }
                Some(ImagePreviewStatus::Error(err)) => {
                    body = body.child(image_empty_state(
                        "⚠",
                        "Couldn't preview this image",
                        err,
                    ));
                }
                Some(ImagePreviewStatus::Ready(info)) => {
                    let rel_path = selected.clone().unwrap_or_default();
                    let regions = self.image_text.get(&rel_path).cloned().unwrap_or_default();
                    let include_masks =
                        self.image_include.get(&rel_path).cloned().unwrap_or_default();
                    let exclude_masks =
                        self.image_exclude.get(&rel_path).cloned().unwrap_or_default();
                    let loading_text = self.image_text_loading.contains(&rel_path);
                    let text_error = self.image_text_errors.get(&rel_path).cloned();
                    let has_result = self.image_text.contains_key(&rel_path);
                    let tool_color = match self.image_tool {
                        ImageTool::Box => accent(),
                        ImageTool::Include => green(),
                        ImageTool::Exclude => red(),
                    };

                    let img_dims = match (info.width, info.height) {
                        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
                        _ => None,
                    };
                    let stage_size = self.image_stage_size.clone();
                    let stage_bounds_cell = self.image_stage_bounds.clone();
                    let measure_canvas = gpui::canvas(
                        move |bounds, window, _cx| {
                            stage_bounds_cell.set(Some(bounds));
                            let w: f32 = bounds.size.width.into();
                            let h: f32 = bounds.size.height.into();
                            if w <= 0.0 || h <= 0.0 {
                                return;
                            }
                            let changed = stage_size
                                .get()
                                .map(|(ow, oh)| {
                                    (ow - w).abs() > 0.5 || (oh - h).abs() > 0.5
                                })
                                .unwrap_or(true);
                            if changed {
                                stage_size.set(Some((w, h)));
                                window.request_animation_frame();
                            }
                        },
                        |_bounds, _t, _w, _cx| {},
                    )
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full();

                    let mut stage = gpui::div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .items_center()
                        .justify_center()
                        .child(measure_canvas);

                    if let (Some((img_w, img_h)), Some((stage_w, stage_h))) =
                        (img_dims, self.image_stage_size.get())
                    {
                        let base_scale = (stage_w / img_w).min(stage_h / img_h).max(0.01);
                        let zoom = self.image_zoom.clamp(0.25, 8.0);
                        let scale = base_scale * zoom;
                        let disp_w = img_w * scale;
                        let disp_h = img_h * scale;
                        let frame_left = (stage_w - disp_w) / 2.0 + self.image_pan.0;
                        let frame_top = (stage_h - disp_h) / 2.0 + self.image_pan.1;
                        let boxes_for_paint = regions.clone();
                        let include_for_paint = include_masks.clone();
                        let exclude_for_paint = exclude_masks.clone();
                        let ai_view_for_paint =
                            self.image_show_ai_view && !exclude_masks.is_empty();
                        let selected_for_paint = self.selected_ocr_item;
                        let drag_for_paint = self.image_box_drag;
                        let tool_color_paint = tool_color;
                        let frame_bounds_cell = self.image_frame_bounds.clone();
                        let overlay = gpui::canvas(
                            move |bounds, _w, _cx| {
                                frame_bounds_cell.set(Some(bounds));
                            },
                            move |bounds, _t, w, _cx| {
                                let bw: f32 = bounds.size.width.into();
                                let bh: f32 = bounds.size.height.into();
                                if bw <= 0.0 || bh <= 0.0 {
                                    return;
                                }
                                let accent_border = gpui::Hsla::from(rgb(accent()));
                                let include_border = gpui::Hsla::from(rgb(green()));
                                let exclude_border = gpui::Hsla::from(rgb(red()));
                                for mask in &include_for_paint {
                                    let x0 = mask.x0 / 1000.0 * bw;
                                    let y0 = mask.y0 / 1000.0 * bh;
                                    let x1 = mask.x1 / 1000.0 * bw;
                                    let y1 = mask.y1 / 1000.0 * bh;
                                    let fill: gpui::Background =
                                        gpui::rgba((green() << 8) | 0x2a).into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(1.8)),
                                        border_color: include_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                for mask in &exclude_for_paint {
                                    let x0 = mask.x0 / 1000.0 * bw;
                                    let y0 = mask.y0 / 1000.0 * bh;
                                    let x1 = mask.x1 / 1000.0 * bw;
                                    let y1 = mask.y1 / 1000.0 * bh;
                                    let fill: gpui::Background = gpui::rgba(
                                        (red() << 8)
                                            | if ai_view_for_paint { 0x12 } else { 0x38 },
                                    )
                                    .into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(1.8)),
                                        border_color: exclude_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                for (idx, region) in boxes_for_paint.iter().enumerate() {
                                    let selected = selected_for_paint == Some(idx);
                                    let x0 = region.x0 / 1000.0 * bw;
                                    let y0 = region.y0 / 1000.0 * bh;
                                    let x1 = region.x1 / 1000.0 * bw;
                                    let y1 = region.y1 / 1000.0 * bh;
                                    let fill: gpui::Background = gpui::rgba(
                                        (accent() << 8)
                                            | if selected { 0x44 } else { 0x22 },
                                    )
                                    .into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(if selected {
                                            2.5
                                        } else {
                                            1.5
                                        })),
                                        border_color: accent_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                if let Some(drag) = drag_for_paint {
                                    let x0 = drag.start_x.min(drag.cur_x) / 1000.0 * bw;
                                    let y0 = drag.start_y.min(drag.cur_y) / 1000.0 * bh;
                                    let x1 = drag.start_x.max(drag.cur_x) / 1000.0 * bw;
                                    let y1 = drag.start_y.max(drag.cur_y) / 1000.0 * bh;
                                    let fill: gpui::Background =
                                        gpui::rgba((tool_color_paint << 8) | 0x55).into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(2.0)),
                                                px((y1 - y0).max(2.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(2.0)),
                                        border_color: gpui::Hsla::from(rgb(tool_color_paint)),
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                            },
                        )
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full();

                        let frame_bounds = self.image_frame_bounds.clone();
                        let frame_weak = cx.entity().downgrade();
                        let frame_weak_middle = frame_weak.clone();
                        let display_path = if self.image_show_ai_view {
                            self.image_ai_preview_path
                                .clone()
                                .unwrap_or_else(|| info.cache_path.clone())
                        } else {
                            info.cache_path.clone()
                        };
                        let checkerboard_canvas = gpui::canvas(
                            |_bounds, _w, _cx| {},
                            move |bounds, _t, w, _cx| {
                                let bw: f32 = bounds.size.width.into();
                                let bh: f32 = bounds.size.height.into();
                                if bw <= 0.0 || bh <= 0.0 {
                                    return;
                                }
                                let cell = 10.0_f32;
                                let cols = (bw / cell).ceil() as usize;
                                let rows = (bh / cell).ceil() as usize;
                                let light: gpui::Background =
                                    gpui::rgba(0xF2F2F2FF).into();
                                let dark: gpui::Background =
                                    gpui::rgba(0xC8C8C8FF).into();
                                let border_hsla = gpui::Hsla::from(rgb(border()));
                                for row in 0..rows {
                                    let y = row as f32 * cell;
                                    let h = (bh - y).min(cell);
                                    for col in 0..cols {
                                        let x = col as f32 * cell;
                                        let wpx = (bw - x).min(cell);
                                        w.paint_quad(gpui::PaintQuad {
                                            bounds: gpui::Bounds::new(
                                                bounds.origin
                                                    + gpui::point(px(x), px(y)),
                                                gpui::size(px(wpx), px(h)),
                                            ),
                                            corner_radii: gpui::Corners::default(),
                                            background: if (row + col) % 2 == 0 {
                                                light.clone()
                                            } else {
                                                dark.clone()
                                            },
                                            border_widths: gpui::Edges::all(px(0.0)),
                                            border_color: border_hsla,
                                            border_style: gpui::BorderStyle::default(),
                                        });
                                    }
                                }
                            },
                        )
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full();
                        let show_checkerboard = self.image_show_checkerboard;
                        let frame = gpui::div()
                            .id("image-frame")
                            .relative()
                            .absolute()
                            .left(px(frame_left))
                            .top(px(frame_top))
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .child(if show_checkerboard {
                                gpui::div()
                                    .absolute()
                                    .left(px(0.))
                                    .top(px(0.))
                                    .w_full()
                                    .h_full()
                                    .child(checkerboard_canvas)
                                    .into_any_element()
                            } else {
                                gpui::div().into_any_element()
                            })
                            .child(
                                gpui::img(display_path)
                                    .relative()
                                    .w(px(disp_w))
                                    .h(px(disp_h))
                                    .object_fit(gpui::ObjectFit::Fill),
                            )
                            .child(overlay)
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                move |ev: &gpui::MouseDownEvent,
                                      w: &mut gpui::Window,
                                      cx: &mut gpui::App| {
                                    let Some(bounds) = frame_bounds.get() else {
                                        return;
                                    };
                                    let bw: f32 = bounds.size.width.into();
                                    let bh: f32 = bounds.size.height.into();
                                    if bw <= 0.0 || bh <= 0.0 {
                                        return;
                                    }
                                    let origin_x: f32 = bounds.origin.x.into();
                                    let origin_y: f32 = bounds.origin.y.into();
                                    let px_x: f32 = ev.position.x.into();
                                    let px_y: f32 = ev.position.y.into();
                                    let nx = ((px_x - origin_x) / bw * 1000.0)
                                        .clamp(0.0, 1000.0);
                                    let ny = ((px_y - origin_y) / bh * 1000.0)
                                        .clamp(0.0, 1000.0);
                                    let pan = ev.modifiers.alt;
                                    let _ = frame_weak.update(
                                        cx,
                                        |state: &mut AppState,
                                         cx: &mut gpui::Context<AppState>| {
                                            state.image_view_focus.focus(w);
                                            if pan {
                                                state.image_pan_drag = Some(ImagePanDrag {
                                                    start_x: px_x,
                                                    start_y: px_y,
                                                    start_pan_x: state.image_pan.0,
                                                    start_pan_y: state.image_pan.1,
                                                });
                                                state.image_box_drag = None;
                                                cx.notify();
                                                return;
                                            }
                                            if state.image_tool == ImageTool::Box
                                                && state.selected_ocr_item.is_none()
                                            {
                                                return;
                                            }
                                            state.image_box_drag = Some(ImageBoxDrag {
                                                start_x: nx,
                                                start_y: ny,
                                                cur_x: nx,
                                                cur_y: ny,
                                            });
                                            cx.notify();
                                        },
                                    );
                                },
                            )
                            .on_mouse_down(
                                gpui::MouseButton::Middle,
                                move |ev: &gpui::MouseDownEvent,
                                      _w: &mut gpui::Window,
                                      cx: &mut gpui::App| {
                                    let px_x: f32 = ev.position.x.into();
                                    let py_y: f32 = ev.position.y.into();
                                    let _ = frame_weak_middle.update(
                                        cx,
                                        |state: &mut AppState,
                                         cx: &mut gpui::Context<AppState>| {
                                            state.image_pan_drag = Some(ImagePanDrag {
                                                start_x: px_x,
                                                start_y: py_y,
                                                start_pan_x: state.image_pan.0,
                                                start_pan_y: state.image_pan.1,
                                            });
                                            state.image_box_drag = None;
                                            cx.notify();
                                        },
                                    );
                                },
                            );
                        stage = stage.child(frame);
                    } else if img_dims.is_none() {
                        stage = stage.child(
                            gpui::img(info.cache_path.clone())
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain),
                        );
                    }
                    let preview_area = gpui::div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .p_4()
                        .bg(rgb(surface_alt()))
                        .overflow_hidden()
                        .child(stage)
                        .on_scroll_wheel(cx.listener(
                            |state: &mut Self,
                             ev: &gpui::ScrollWheelEvent,
                             _w,
                             cx| {
                                let delta = match ev.delta {
                                    gpui::ScrollDelta::Lines(p) => p.y,
                                    gpui::ScrollDelta::Pixels(p) => {
                                        f32::from(p.y) / 100.0
                                    }
                                };
                                if delta == 0.0 {
                                    return;
                                }
                                let factor = (delta * 0.18).exp();
                                let mx: f32 = ev.position.x.into();
                                let my: f32 = ev.position.y.into();
                                state.zoom_image_at(mx, my, factor);
                                cx.notify();
                            },
                        ));

                    let mut side = gpui::div()
                        .flex()
                        .flex_col()
                        .w(px(290.))
                        .flex_shrink_0()
                        .min_h_0()
                        .h_full()
                        .bg(rgb(surface()))
                        .border_l_1()
                        .border_color(rgb(border()));
                    let side_title = if loading_text {
                        "TEXT IN IMAGE · detecting…".to_string()
                    } else if has_result {
                        format!("TEXT IN IMAGE · {}", regions.len())
                    } else {
                        "TEXT IN IMAGE".to_string()
                    };
                    let translating_image = self.image_translate_loading.contains(&rel_path);
                    let all_translated = has_result
                        && !regions.is_empty()
                        && regions.iter().all(|r| {
                            !r.translation.as_deref().unwrap_or("").trim().is_empty()
                        });
                    let image_applied = self.image_is_applied(&rel_path);
                    let image_apply_busy =
                        self.image_apply_busy.as_deref() == Some(rel_path.as_str());
                    let mut side_header = gpui::div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(rgb(border()))
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_faint()))
                                        .child(side_title),
                                ),
                        );
                    if (has_result && !regions.is_empty() && !loading_text)
                        || image_applied
                    {
                        let mut actions =
                            gpui::div().flex().items_center().gap_1().w_full();
                        if has_result && !regions.is_empty() && !loading_text {
                            let translate_label = if translating_image {
                                "⏳ Translating…"
                            } else if all_translated {
                                "♻ Re-translate"
                            } else {
                                "⚡ Translate"
                            };
                            actions = actions.child(
                                gpui::div()
                                    .id("translate-image-text-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if translating_image {
                                        rgb(text_faint())
                                    } else {
                                        rgb(text_primary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.translate_selected_image_text(cx);
                                        },
                                    ))
                                    .child(translate_label),
                            );
                        }
                        if image_applied {
                            actions = actions.child(
                                gpui::div()
                                    .id("undo-image-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(red()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if image_apply_busy {
                                        rgb(text_faint())
                                    } else {
                                        rgb(red())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.undo_selected_image(cx);
                                        },
                                    ))
                                    .child(if image_apply_busy {
                                        "↺ Restoring…"
                                    } else {
                                        "↺ Undo translation"
                                    }),
                            );
                        } else {
                            actions = actions.child(
                                gpui::div()
                                    .id("apply-image-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(accent()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if image_apply_busy {
                                        rgb(text_faint())
                                    } else {
                                        rgb(accent())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.apply_selected_image(cx);
                                        },
                                    ))
                                    .child(if image_apply_busy {
                                        "Applying…"
                                    } else {
                                        "✓ Apply translation"
                                    }),
                            );
                        }
                        side_header = side_header.child(actions);
                    }
                    side = side.child(side_header);

                    let mut tool_row = gpui::div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(border()));
                    for (idx, (tool, label, color)) in [
                        (ImageTool::Box, "Box", accent()),
                        (ImageTool::Include, "✓ Check", green()),
                        (ImageTool::Exclude, "✕ Hide", red()),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let active = self.image_tool == tool;
                        tool_row = tool_row.child(
                            gpui::div()
                                .id(("image-tool", idx))
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(if active {
                                    rgb(color)
                                } else {
                                    rgb(border())
                                })
                                .bg(if active {
                                    rgb(surface_alt())
                                } else {
                                    rgb(surface())
                                })
                                .text_xs()
                                .font_weight(if active {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    rgb(color)
                                } else {
                                    rgb(text_secondary())
                                })
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(cx.listener(
                                    move |state: &mut Self,
                                          _ev: &gpui::ClickEvent,
                                          _w,
                                          cx| {
                                        state.image_tool = tool;
                                        state.image_box_drag = None;
                                        cx.notify();
                                    },
                                ))
                                .child(label),
                        );
                    }
                    side = side.child(tool_row);

                    let ai_view_checked = self.image_show_ai_view;
                    let checkerboard_checked = self.image_show_checkerboard;
                    side = side.child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(rgb(border()))
                            .child(
                                gpui::div()
                                    .id("ai-view-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.image_show_ai_view =
                                                !state.image_show_ai_view;
                                            if state.image_show_ai_view {
                                                state.refresh_ai_preview();
                                            } else {
                                                state.image_ai_preview_path = None;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(16.))
                                            .h(px(16.))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if ai_view_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(border())
                                            })
                                            .bg(if ai_view_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(surface())
                                            })
                                            .text_xs()
                                            .text_color(rgb(cta_text()))
                                            .child(if ai_view_checked { "✓" } else { "" }),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(if ai_view_checked {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_secondary())
                                            })
                                            .child("Show AI view (blocked areas hidden)"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .id("checkerboard-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.image_show_checkerboard =
                                                !state.image_show_checkerboard;
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(16.))
                                            .h(px(16.))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if checkerboard_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(border())
                                            })
                                            .bg(if checkerboard_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(surface())
                                            })
                                            .text_xs()
                                            .text_color(rgb(cta_text()))
                                            .child(if checkerboard_checked {
                                                "✓"
                                            } else {
                                                ""
                                            }),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(if checkerboard_checked {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_secondary())
                                            })
                                            .child("Checkerboard background"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child(format!(
                                                "Zoom {}% · scroll",
                                                (self.image_zoom * 100.0).round() as i32
                                            )),
                                    )
                                    .child(
                                        gpui::div()
                                            .id("image-zoom-reset")
                                            .px_2()
                                            .py_1()
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(rgb(border()))
                                            .bg(rgb(surface_alt()))
                                            .text_xs()
                                            .text_color(rgb(text_primary()))
                                            .hover(|s| s.bg(rgb(border())))
                                            .on_click(cx.listener(
                                                |state: &mut Self,
                                                 _ev: &gpui::ClickEvent,
                                                 _w,
                                                 cx| {
                                                    state.reset_image_view();
                                                    cx.notify();
                                                },
                                            ))
                                            .child("Reset"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Middle-drag or Alt-drag to pan"),
                            ),
                    );

                    let mut side_body = gpui::div()
                        .id("image-text-results")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll();

                    if !include_masks.is_empty() || !exclude_masks.is_empty() {
                        side_body = side_body.child(
                            gpui::div()
                                .px_4()
                                .py_2()
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("AREAS"),
                        );
                        for (i, mask) in include_masks.iter().enumerate() {
                            let (px0, py0, px1, py1) = match (info.width, info.height) {
                                (Some(w), Some(h)) => mask.pixel_rect(w, h),
                                _ => (
                                    mask.x0.round() as u32,
                                    mask.y0.round() as u32,
                                    mask.x1.round() as u32,
                                    mask.y1.round() as u32,
                                ),
                            };
                            let rel = rel_path.clone();
                            let rel_ctx = rel_path.clone();
                            let label = if mask.name.trim().is_empty() {
                                format!("Check area {}", i + 1)
                            } else {
                                mask.name.clone()
                            };
                            side_body = side_body.child(
                                gpui::div()
                                    .id(("inc-area", i))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_4()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(
                                            move |state: &mut Self,
                                                  ev: &gpui::MouseDownEvent,
                                                  _w,
                                                  cx| {
                                                state.menu = Some(ContextMenuState {
                                                    target: MenuTarget::ImageArea {
                                                        rel: rel_ctx.clone(),
                                                        include: true,
                                                        index: i,
                                                    },
                                                    x: ev.position.x.into(),
                                                    y: ev.position.y.into(),
                                                    submenu_open: false,
                                                });
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .child(
                                        gpui::div()
                                            .w_2()
                                            .h_2()
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(rgb(green())),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgb(text_primary()))
                                                    .child(label),
                                            )
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .text_color(rgb(text_faint()))
                                                    .child(format!(
                                                        "{}×{} px · @{},{}",
                                                        px1.saturating_sub(px0),
                                                        py1.saturating_sub(py0),
                                                        px0,
                                                        py0
                                                    )),
                                            ),
                                    )
                                    .child(
                                        gpui::div()
                                            .id(("del-inc-area", i))
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .hover(|s| {
                                                s.text_color(rgb(red()))
                                                    .bg(rgb(surface_alt()))
                                            })
                                            .on_click(cx.listener(
                                                move |state: &mut Self,
                                                      _ev: &gpui::ClickEvent,
                                                      _w,
                                                      cx| {
                                                    state.remove_image_mask(&rel, true, i, cx);
                                                },
                                            ))
                                            .child("✕"),
                                    ),
                            );
                        }
                        for (i, mask) in exclude_masks.iter().enumerate() {
                            let (px0, py0, px1, py1) = match (info.width, info.height) {
                                (Some(w), Some(h)) => mask.pixel_rect(w, h),
                                _ => (
                                    mask.x0.round() as u32,
                                    mask.y0.round() as u32,
                                    mask.x1.round() as u32,
                                    mask.y1.round() as u32,
                                ),
                            };
                            let rel = rel_path.clone();
                            let rel_ctx = rel_path.clone();
                            let label = if mask.name.trim().is_empty() {
                                format!("Hide area {}", i + 1)
                            } else {
                                mask.name.clone()
                            };
                            side_body = side_body.child(
                                gpui::div()
                                    .id(("exc-area", i))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_4()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(
                                            move |state: &mut Self,
                                                  ev: &gpui::MouseDownEvent,
                                                  _w,
                                                  cx| {
                                                state.menu = Some(ContextMenuState {
                                                    target: MenuTarget::ImageArea {
                                                        rel: rel_ctx.clone(),
                                                        include: false,
                                                        index: i,
                                                    },
                                                    x: ev.position.x.into(),
                                                    y: ev.position.y.into(),
                                                    submenu_open: false,
                                                });
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .child(
                                        gpui::div()
                                            .w_2()
                                            .h_2()
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(rgb(red())),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgb(text_primary()))
                                                    .child(label),
                                            )
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .text_color(rgb(text_faint()))
                                                    .child(format!(
                                                        "{}×{} px · @{},{}",
                                                        px1.saturating_sub(px0),
                                                        py1.saturating_sub(py0),
                                                        px0,
                                                        py0
                                                    )),
                                            ),
                                    )
                                    .child(
                                        gpui::div()
                                            .id(("del-exc-area", i))
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .hover(|s| {
                                                s.text_color(rgb(red()))
                                                    .bg(rgb(surface_alt()))
                                            })
                                            .on_click(cx.listener(
                                                move |state: &mut Self,
                                                      _ev: &gpui::ClickEvent,
                                                      _w,
                                                      cx| {
                                                    state.remove_image_mask(&rel, false, i, cx);
                                                },
                                            ))
                                            .child("✕"),
                                    ),
                            );
                        }
                    }

                    if loading_text {
                        side_body = side_body.child(image_empty_state(
                            "⏳",
                            "Detecting text…",
                            "Reading this image with the Ollama vision model",
                        ));
                    } else if let Some(err) = text_error {
                        side_body = side_body.child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap_2()
                                .p_4()
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(red()))
                                        .child("Couldn't extract text"),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_secondary()))
                                        .cjk_font_for(&err)
                                        .child(err.clone()),
                                )
                                .child(
                                    gpui::div().flex().child(
                                        gpui::div()
                                            .id("detect-image-text-retry")
                                            .mt_1()
                                            .px_3()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(surface_alt()))
                                            .border_1()
                                            .border_color(rgb(border()))
                                            .text_sm()
                                            .text_color(rgb(text_primary()))
                                            .hover(|s| s.bg(rgb(border())))
                                            .on_click(cx.listener(
                                                |state: &mut Self,
                                                 _ev: &gpui::ClickEvent,
                                                 _w,
                                                 cx| {
                                                    state.extract_selected_image_text(cx);
                                                },
                                            ))
                                            .child("Try again"),
                                    ),
                                ),
                        );
                    } else if has_result {
                        if regions.is_empty() {
                            side_body = side_body.child(image_empty_state(
                                "∅",
                                "No text detected",
                                "Try another image or re-run detection",
                            ));
                        } else {
                            for (i, region) in regions.iter().enumerate() {
                                let (px0, py0, px1, py1) = match (info.width, info.height) {
                                    (Some(w), Some(h)) => region.pixel_rect(w, h),
                                    _ => (
                                        region.x0.round() as u32,
                                        region.y0.round() as u32,
                                        region.x1.round() as u32,
                                        region.y1.round() as u32,
                                    ),
                                };
                                let w_px = px1.saturating_sub(px0);
                                let h_px = py1.saturating_sub(py0);
                                let is_selected = self.selected_ocr_item == Some(i);
                                side_body = side_body.child(
                                    gpui::div()
                                        .id(("ocr-item", i))
                                        .flex()
                                        .items_start()
                                        .gap_2()
                                        .px_4()
                                        .py_3()
                                        .bg(if is_selected {
                                            rgb(surface_alt())
                                        } else {
                                            rgb(surface())
                                        })
                                        .border_b_1()
                                        .border_color(rgb(border_soft()))
                                        .hover(|s| s.bg(rgb(surface_alt())))
                                        .on_click(cx.listener(
                                            move |state: &mut Self,
                                                  _ev: &gpui::ClickEvent,
                                                  _w,
                                                  cx| {
                                                state.selected_ocr_item = Some(i);
                                                state.image_box_drag = None;
                                                cx.notify();
                                            },
                                        ))
                                        .child(
                                            gpui::div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .w(px(20.))
                                                .h(px(20.))
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .child(format!("{}", i + 1)),
                                        )
                                        .child(
                                            gpui::div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    gpui::div()
                                                        .text_sm()
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgb(text_primary()))
                                                        .cjk_font_for(&region.text)
                                                        .child(region.text.clone()),
                                                )
                                                .child({
                                                    let tr = region
                                                        .translation
                                                        .as_deref()
                                                        .unwrap_or("")
                                                        .trim();
                                                    let (text, color) = if tr.is_empty() {
                                                        ("→ —".to_string(), text_faint())
                                                    } else {
                                                        (format!("→ {tr}"), green())
                                                    };
                                                    gpui::div()
                                                        .text_sm()
                                                        .text_color(rgb(color))
                                                        .cjk_font_for(&text)
                                                        .child(text)
                                                })
                                                .child(
                                                    gpui::div()
                                                        .text_xs()
                                                        .text_color(rgb(text_faint()))
                                                        .child(format!(
                                                            "{w_px}×{h_px} px · @{px0},{py0}"
                                                        )),
                                                ),
                                        )
                                        .child({
                                            let rel_style = rel_path.clone();
                                            gpui::div()
                                                .id(("ocr-style", i))
                                                .px_2()
                                                .py_1()
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(rgb(border()))
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .hover(|s| s.bg(rgb(border())))
                                                .on_click(cx.listener(
                                                    move |state: &mut Self,
                                                          _ev: &gpui::ClickEvent,
                                                          w,
                                                          cx| {
                                                        state.selected_ocr_item = Some(i);
                                                        state.image_box_drag = None;
                                                        state.open_text_style_edit(
                                                            rel_style.clone(),
                                                            i,
                                                            w,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child("Style")
                                        })
                                        .child({
                                            let rel_hide = rel_path.clone();
                                            gpui::div()
                                                .id(("ocr-hide", i))
                                                .px_2()
                                                .py_1()
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(rgb(border()))
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .hover(|s| {
                                                    s.bg(rgb(border()))
                                                        .text_color(rgb(red()))
                                                })
                                                .on_click(cx.listener(
                                                    move |state: &mut Self,
                                                          _ev: &gpui::ClickEvent,
                                                          _w,
                                                          cx| {
                                                        state.hide_image_text(
                                                            &rel_hide,
                                                            i,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child("Hide")
                                        }),
                                );
                            }
                        }
                    } else {
                        side_body = side_body.child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .p_4()
                                .child(gpui::div().text_2xl().child("🔤"))
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(text_secondary()))
                                        .child("No text extracted yet"),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_center()
                                        .text_color(rgb(text_faint()))
                                        .child(
                                            "Extract text to read labels, names and numbers baked into this image.",
                                        ),
                                )
                                .child(
                                    gpui::div()
                                        .id("detect-image-text-empty")
                                        .mt_1()
                                        .px_3()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(surface_alt()))
                                        .border_1()
                                        .border_color(rgb(border()))
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(text_primary()))
                                        .hover(|s| s.bg(rgb(border())))
                                        .on_click(cx.listener(
                                            |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                                state.extract_selected_image_text(cx);
                                            },
                                        ))
                                        .child("Extract text"),
                                ),
                        );
                    }
                    side = side.child(side_body);
                    let hint = match self.image_tool {
                        ImageTool::Box => {
                            if self.selected_ocr_item.is_some() && !regions.is_empty() {
                                Some("Drag on the image to redraw the selected box")
                            } else {
                                None
                            }
                        }
                        ImageTool::Include => {
                            Some("Drag on the image to mark an area to check")
                        }
                        ImageTool::Exclude => {
                            Some("Drag on the image to hide an area from the AI")
                        }
                    };
                    if let Some(hint) = hint {
                        side = side.child(
                            gpui::div()
                                .px_4()
                                .py_2()
                                .border_t_1()
                                .border_color(rgb(border()))
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child(hint),
                        );
                    }

                    body = body.child(
                        gpui::div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .w_full()
                            .child(preview_area)
                            .child(side),
                    );
                }
                None => {
                    body = body.child(image_empty_state(
                        "🖼",
                        "Select an image to preview",
                        "",
                    ));
                }
            }
        }
        panel.child(header).child(body)
    }
}

impl gpui::Render for AppState {
    fn render(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let sim = std::env::var("MIMA_SIM_FILES").is_ok();
        if sim {
            eprintln!("[mima] render enter {:?}", self.selected_file);
        }
        let has_game = self.table.is_some();
        let translated = self
            .table
            .as_ref()
            .map(|t| t.strings.iter().filter(|s| !s.translation.as_deref().unwrap_or("").is_empty()).count())
            .unwrap_or(0);
        let total = self.table.as_ref().map(|t| t.strings.len()).unwrap_or(0);

        let image_view_focus = self.image_view_focus.clone();
        let mut root = gpui::div()
            .track_focus(&image_view_focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(canvas()));

        // Arrow Up/Down in the image viewer steps through the visible image
        // files in the sidebar (folders are skipped). Modal inputs keep their
        // own arrow-key handling because the modals guard is checked here.
        let image_viewer_active = self.active_nav == NavPage::Projects
            && !self.show_projects
            && self.table.is_some()
            && self.project_tab == ProjectTab::Images;
        let image_keys_blocked = self.menu.is_some()
            || self.new_project_dialog.is_some()
            || self.project_settings.is_some()
            || self.area_rename.is_some()
            || self.text_style_edit.is_some()
            || self.editing.is_some();
        if image_viewer_active && !image_keys_blocked {
            root = root.on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let modifiers = &ev.keystroke.modifiers;
                    if modifiers.control
                        || modifiers.alt
                        || modifiers.platform
                        || modifiers.shift
                    {
                        return;
                    }
                    match ev.keystroke.key.as_str() {
                        "up" | "left" => state.step_selected_image(-1, cx),
                        "down" | "right" => state.step_selected_image(1, cx),
                        _ => return,
                    }
                    cx.notify();
                },
            ));
        }

        // ─── top nav bar ───
        let mut nav = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_2()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()));

        // brand
        nav = nav.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .w_5()
                        .h_5()
                        .bg(rgb(accent()))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(cta_text()))
                                .child("M"),
                        ),
                )
                .child(
                    gpui::div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_primary()))
                        .child("Mima"),
                ),
        );

        nav = nav.child(gpui::div().w_4());

        // nav items with icons
        let nav_items: Vec<(&str, &str)> = vec![
            ("📂", "Projects"),
            ("💾", "Save Editor"),
            ("🎮", "Cheats"),
            ("⚙", "Settings"),
        ];

        for (ni, (icon, label)) in nav_items.iter().enumerate() {
            let page = match ni {
                0 => NavPage::Projects,
                1 => NavPage::SaveEditor,
                2 => NavPage::Cheats,
                _ => NavPage::Settings,
            };
            let is_active = self.active_nav == page;

            if is_active {
                nav = nav.child(
                    gpui::div()
                        .id(("nav", ni))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_1()
                        .bg(rgb(surface_alt()))
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_primary()))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.go_to(page, cx);
                                cx.notify();
                            },
                        ))
                        .child(format!("{icon} {label}")),
                );
            } else {
                nav = nav.child(
                    gpui::div()
                        .id(("nav", ni))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.go_to(page, cx);
                                cx.notify();
                            },
                        ))
                        .child(format!("{icon} {label}")),
                );
            }
        }

        nav = nav.child(gpui::div().flex_1());
        if has_game {
            let applied = self.translations_applied;
            nav = nav.child(
                gpui::div()
                    .id("apply-translations-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.apply_translations(cx);
                            cx.notify();
                        },
                    ))
                    .child("⤓ Apply translations"),
            );
            nav = nav.child(
                gpui::div()
                    .id("undo-translations-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(if applied {
                        text_primary()
                    } else {
                        text_faint()
                    }))
                    .hover(move |s| {
                        if applied {
                            s.bg(rgb(border()))
                        } else {
                            s
                        }
                    })
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.undo_translations(cx);
                            cx.notify();
                        },
                    ))
                    .child("↺ Undo translations"),
            );
        }
        if has_game {
            nav = nav.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_full()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child(self.engine_label.clone()),
            );
        }

        root = root.child(nav);

        // ─── main content ───
        // Aligns to TOP, not centered. Two views: dashboard or editor.
        let mut content = gpui::div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_start()
            .px_8()
            .py_6()
            .w_full();

        if self.active_nav == NavPage::Glossary {
            // ── GLOSSARY VIEW ──
            let mut view = gpui::div()
                .flex()
                .flex_col()
                .gap_4()
                .w_full()
                .flex_1()
                .min_h_0();

            view = view.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .w_full()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Glossary"),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Names, places and terms reused verbatim in every translation."),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("glossary-back-btn")
                            .mr_2()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.active_nav = NavPage::Projects;
                                    state.show_projects = false;
                                    cx.notify();
                                },
                            ))
                            .child("← Back to editor"),
                    )
                    .child(
                        gpui::div()
                            .id("glossary-import-btn")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(accent()))
                            .bg(rgb(surface_alt()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.import_glossary(cx);
                                    cx.notify();
                                },
                            ))
                            .child("⬆ Import glossary.json"),
                    ),
            );

            let mut card = gpui::div()
                .id("glossary-card")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .overflow_hidden();

            if self.glossary.entries.is_empty() {
                card = card.child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .w_full()
                        .py_16()
                        .child(
                            gpui::div()
                                .text_2xl()
                                .text_color(rgb(text_faint()))
                                .child("📖"),
                        )
                        .child(
                            gpui::div()
                                .text_lg()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_secondary()))
                                .child("No glossary terms yet"),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("Import a glossary.json (for example from an XLibrary pack), \
                                        or edit glossary.json in the project folder."),
                        ),
                );
            } else {
                card = card.child(
                    gpui::div()
                        .flex()
                        .px_4()
                        .py_3()
                        .gap_4()
                        .border_b_1()
                        .border_color(rgb(border()))
                        .child(
                            gpui::div()
                                .flex_1()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("Source"),
                        )
                        .child(gpui::div().w_6())
                        .child(
                            gpui::div()
                                .flex_1()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("Target"),
                        ),
                );

                let entries = std::sync::Arc::new(self.glossary.entries.clone());
                card = card.child(
                    gpui::uniform_list(
                        "glossary-list",
                        entries.len(),
                        move |range, _w, cx: &mut App| {
                            let entries = entries.clone();
                            let _ = cx;
                            range
                                .map(|i| {
                                    let e = &entries[i];
                                    gpui::div()
                                        .id(("gl", i))
                                        .flex()
                                        .items_center()
                                        .h(px(32.))
                                        .w_full()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .px_4()
                                        .gap_4()
                                        .border_b_1()
                                        .border_color(rgb(border_soft()))
                                        .hover(|s| s.bg(rgb(surface_alt())))
                                        .child(
                                            gpui::div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_sm()
                                                .cjk_font_for(&e.source)
                                                .text_color(rgb(text_secondary()))
                                                .child(e.source.clone()),
                                        )
                                        .child(
                                            gpui::div()
                                                .w_6()
                                                .text_sm()
                                                .text_color(rgb(text_faint()))
                                                .child("→"),
                                        )
                                        .child(
                                            gpui::div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_sm()
                                                .cjk_font_for(&e.target)
                                                .text_color(rgb(text_primary()))
                                                .child(e.target.clone()),
                                        )
                                })
                                .collect()
                        },
                    )
                    .w_full()
                    .flex_1()
                    .min_h_0(),
                );
            }

            view = view.child(card);
            content = content.child(view);

        } else if self.active_nav == NavPage::Settings {
            // ── SETTINGS VIEW ──
            let mut settings_view = gpui::div()
                .id("settings-root")
                .flex()
                .flex_col()
                .gap_5()
                .w_full()
                .flex_1()
                .min_h_0();

            // header
            settings_view = settings_view.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .w_full()
                    .pb_4()
                    .border_b_1()
                    .border_color(rgb(border()))
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Settings"),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Mima runs fully local — point it at your Ollama instance."),
                            ),
                    )
                    .child(gpui::div().flex_1()),
            );

            // ── AI Engine card ──
            let mut ai_card = gpui::div()
                .id("ai-card")
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(960.))
                .flex_shrink_0()
                .px_4()
                .py_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg();

            ai_card = ai_card
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("OLLAMA"),
                        )
                        .child(gpui::div().flex_1())
                        .child(
                            gpui::div()
                                .id("refresh-models-btn")
                                .px_3()
                                .py_1()
                                .text_sm()
                                .text_color(rgb(accent()))
                                .hover(|s| s.bg(rgb(surface_alt())).rounded_md())
                                .on_click(cx.listener(
                                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                        state.fetch_models(cx);
                                        cx.notify();
                                    },
                                ))
                                .child("↻ Refresh"),
                        ),
                )
                // host row
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Ollama host"),
                        )
                        .child(gpui::div().flex_1())
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .child(self.settings.ollama_host.clone()),
                        )
                        .child(
                            gpui::div().w_2().h_2().rounded_full().bg(match &self.models_status {
                                ModelsStatus::Loaded => rgb(green()),
                                ModelsStatus::Loading => rgb(yellow()),
                                ModelsStatus::Error(_) => rgb(red()),
                                ModelsStatus::NotLoaded => rgb(text_faint()),
                            }),
                        ),
                )
                // port row with stepper
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Port"),
                        )
                        .child(gpui::div().flex_1())
                        .child(
                            gpui::div()
                                .id("port-minus-btn")
                                .w_6()
                                .h_6()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                        state.set_port(
                                            state.settings.ollama_port.saturating_sub(1),
                                            cx,
                                        );
                                        cx.notify();
                                    },
                                ))
                                .child("−"),
                        )
                        .child(
                            gpui::div()
                                .w_16()
                                .flex()
                                .justify_center()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .child(self.settings.ollama_port.to_string()),
                        )
                        .child(
                            gpui::div()
                                .id("port-plus-btn")
                                .w_6()
                                .h_6()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                        state.set_port(
                                            state.settings.ollama_port.saturating_add(1),
                                            cx,
                                        );
                                        cx.notify();
                                    },
                                ))
                                .child("+"),
                        ),
                );

            // model list
            ai_card = match &self.models_status {
                ModelsStatus::NotLoaded => ai_card.child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("Model list not loaded yet."),
                ),
                ModelsStatus::Loading => ai_card.child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Fetching installed models from Ollama…"),
                ),
                ModelsStatus::Error(e) => ai_card.child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(red()))
                                .child(format!("Cannot reach Ollama: {e}")),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("Start it with: ollama serve"),
                        ),
                ),
                ModelsStatus::Loaded => {
                    if self.models.is_empty() {
                        ai_card.child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("No models installed. Run: ollama pull <model>"),
                        )
                    } else {
                        let mut list = gpui::div()
                            .id("model-list")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .max_h_96()
                            .overflow_y_scroll();

                        for (mi, name) in self.models.iter().enumerate() {
                            let selected = *name == self.settings.model;
                            list = list.child(
                                gpui::div()
                                    .id(("model", mi))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(if selected {
                                        rgb(surface_alt())
                                    } else {
                                        rgb(surface())
                                    })
                                    .border_1()
                                    .border_color(if selected {
                                        rgb(accent())
                                    } else {
                                        rgb(border())
                                    })
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_click({
                                        let n = name.clone();
                                        cx.listener(
                                            move |state: &mut Self,
                                                  _ev: &gpui::ClickEvent,
                                                  _w,
                                                  cx| {
                                                state.settings.model = n.clone();
                                                save_settings(&state.settings);
                                                state.log(format!(
                                                    "Model set to {}",
                                                    state.settings.model
                                                ));
                                                cx.notify();
                                            },
                                        )
                                    })
                                    .child(if selected {
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(accent()))
                                            .child("✓")
                                    } else {
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("○")
                                    })
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(if selected {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_secondary())
                                            })
                                            .child(name.clone()),
                                    ),
                            );
                        }
                        ai_card.child(list)
                    }
                }
            };


            // ── Translation card ──
            let mut tr_card = gpui::div()
                .id("translation-card")
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(960.))
                .flex_shrink_0()
                .px_4()
                .py_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("LANGUAGES & BATCHING"),
                );

            let mut src_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (i, l) in [
                "Japanese",
                "Chinese",
                "Korean",
                "English",
                "Russian",
                "Spanish",
                "Portuguese",
            ]
            .iter()
            .copied()
            .enumerate()
            {
                let selected = self.settings.source_lang == l;
                src_row = src_row.child(
                    gpui::div()
                        .id(("src-lang", i))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.source_lang = l.to_string();
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(l.to_string()),
                );
            }
            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Source language"),
                    )
                    .child(src_row),
            );

            let mut dst_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (i, l) in [
                "English",
                "Russian",
                "Spanish",
                "Portuguese",
                "French",
                "German",
                "Italian",
            ]
            .iter()
            .copied()
            .enumerate()
            {
                let selected = self.settings.target_lang == l;
                dst_row = dst_row.child(
                    gpui::div()
                        .id(("dst-lang", i))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.target_lang = l.to_string();
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(l.to_string()),
                );
            }
            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Target language"),
                    )
                    .child(dst_row),
            );

            let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (i, (key, label)) in [
                ("default", "Default"),
                ("faithful", "Faithful"),
                ("natural", "Natural"),
                ("localized", "Localized"),
            ]
            .iter()
            .copied()
            .enumerate()
            {
                let selected = self.settings.style == key;
                style_row = style_row.child(
                    gpui::div()
                        .id(("style", i))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.style = key.to_string();
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(label.to_string()),
                );
            }
            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Style"),
                    )
                    .child(style_row)
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Default uses the base instructions. Projects can override this."),
                    ),
            );

            let mut batch_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (i, n) in [10usize, 15, 20, 30, 50].iter().enumerate() {
                let n = *n;
                let selected = self.settings.batch_size == n;
                batch_row = batch_row.child(
                    gpui::div()
                        .id(("batch-size", i))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.batch_size = n;
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(n.to_string()),
                );
            }
            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Batch size (strings per request)"),
                    )
                    .child(batch_row),
            );

            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Model thinking (slower; usually worse for localization)"),
                    )
                    .child(
                        gpui::div()
                            .id("think-toggle")
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .bg(if self.settings.think {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_color(if self.settings.think {
                                rgb(cta_text())
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.settings.think = !state.settings.think;
                                    save_settings(&state.settings);
                                    cx.notify();
                                },
                            ))
                            .child(if self.settings.think { "On" } else { "Off" }),
                    ),
            );

            tr_card = tr_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Auto-wrap translated dialogue to the message window width"),
                    )
                    .child(
                        gpui::div()
                            .id("wrap-dialogue-toggle")
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .bg(if self.settings.wrap_dialogue {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_color(if self.settings.wrap_dialogue {
                                rgb(cta_text())
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.settings.wrap_dialogue =
                                        !state.settings.wrap_dialogue;
                                    save_settings(&state.settings);
                                    cx.notify();
                                },
                            ))
                            .child(if self.settings.wrap_dialogue {
                                "On"
                            } else {
                                "Off"
                            }),
                    ),
            );

            // ── Theme card ──
            let mut theme_card = gpui::div()
                .id("theme-card")
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(960.))
                .flex_shrink_0()
                .px_4()
                .py_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("INTERFACE"),
                );

            let mut theme_row = gpui::div().flex().items_center().gap_1().flex_wrap();
            for (i, (key, label)) in [
                ("light", "Light"),
                ("dark", "Dark"),
                ("dracula", "Dracula"),
                ("custom", "Custom"),
            ]
            .iter()
            .copied()
            .enumerate()
            {
                let selected = self.settings.theme == key;
                theme_row = theme_row.child(
                    gpui::div()
                        .id(("theme", i))
                        .px_3()
                        .py_1()
                        .rounded_sm()
                        .text_sm()
                        .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                        .text_color(if selected {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.theme = key.to_string();
                                save_settings(&state.settings);
                                apply_theme(key);
                                cx.notify();
                            },
                        ))
                        .child(label.to_string()),
                );
            }
            theme_card = theme_card.child(theme_row);
            theme_card = theme_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Custom theme file"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(
                                custom_theme_path()
                                    .map(|p| short_path(&p))
                                    .unwrap_or_else(|| "—".into()),
                            ),
                    ),
            );
            theme_card = theme_card.child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Pick Custom, then edit custom.theme (hex colors) — reselect Custom to reload."),
            );


            // ── Storage card ──
            let storage_card = gpui::div()
                .id("storage-card")
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(960.))
                .flex_shrink_0()
                .px_4()
                .py_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("FILES & LOCATIONS"),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Cache location"),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_wrap()
                                .child({
                                    let selected =
                                        self.settings.cache_target() == CacheLocation::Config;
                                    gpui::div()
                                        .id("cache-location-config")
                                        .px_3()
                                        .py_1()
                                        .rounded_sm()
                                        .text_sm()
                                        .bg(if selected {
                                            rgb(accent())
                                        } else {
                                            rgb(surface_alt())
                                        })
                                        .text_color(if selected {
                                            rgb(cta_text())
                                        } else {
                                            rgb(text_secondary())
                                        })
                                        .hover(|s| s.bg(rgb(border())))
                                        .on_click(cx.listener(
                                            |state: &mut Self, _ev, _w, cx| {
                                                state.set_cache_location(
                                                    CacheLocation::Config,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .child("App config")
                                })
                                .child({
                                    let selected =
                                        self.settings.cache_target() == CacheLocation::Project;
                                    gpui::div()
                                        .id("cache-location-project")
                                        .px_3()
                                        .py_1()
                                        .rounded_sm()
                                        .text_sm()
                                        .bg(if selected {
                                            rgb(accent())
                                        } else {
                                            rgb(surface_alt())
                                        })
                                        .text_color(if selected {
                                            rgb(cta_text())
                                        } else {
                                            rgb(text_secondary())
                                        })
                                        .hover(|s| s.bg(rgb(border())))
                                        .on_click(cx.listener(
                                            |state: &mut Self, _ev, _w, cx| {
                                                state.set_cache_location(
                                                    CacheLocation::Project,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .child("Project (.mima)")
                                }),
                        )
                        .child(
                            gpui::div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child("Per-project strings, glossaries, and backups. Existing caches move when the project is opened or saved."),
                        ),
                )
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Config directory"),
                        )
                        .child(gpui::div().flex_1())
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(
                                    config_dir()
                                        .map(|d| short_path(&d))
                                        .unwrap_or_else(|| "—".into()),
                                ),
                        ),
                )
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Prompt files"),
                        )
                        .child(gpui::div().flex_1())
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(
                                    prompts_dir()
                                        .map(|d| short_path(&d))
                                        .unwrap_or_else(|| "—".into()),
                                ),
                        ),
                )
                .child(
                    gpui::div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("Edit prompts/rpgmaker.txt to customize the AI instructions.\nTokens: {{SOURCE_LANG}}, {{TARGET_LANG}}, {{INSTRUCTION}}, {{GLOSSARY}}."),
                )
                .child(
                    gpui::div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("Projects and settings are stored as plain JSON — edit or back them up freely."),
                );

            // ── MCP card ──
            let (mcp_dot, mcp_label) = match &self.mcp_status {
                McpStatus::Listening => (green(), "Listening"),
                McpStatus::Error(_) => (red(), "Error"),
            };
            let mcp_port = self.settings.mcp_port;
            let endpoint = mcp_endpoint(mcp_port);
            let port_focused = self
                .mcp_port_focus
                .as_ref()
                .map(|h| h.is_focused(&*w))
                .unwrap_or(false);

            let mut mcp_card = gpui::div()
                .id("mcp-card")
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(960.))
                .flex_shrink_0()
                .px_4()
                .py_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("SERVER"),
                        )
                        .child(gpui::div().flex_1())
                        .child(gpui::div().w_2().h_2().rounded_full().bg(rgb(mcp_dot)))
                        .child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_secondary()))
                                .child(mcp_label),
                        ),
                )
                .child(
                    gpui::div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Read project data and start translations from AI clients while Mima is open."),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_faint()))
                                .child("ENDPOINT"),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(surface_alt()))
                                        .border_1()
                                        .border_color(rgb(border()))
                                        .text_sm()
                                        .text_color(rgb(text_primary()))
                                        .child(endpoint.clone()),
                                )
                                .child(self.copy_button(
                                    "copy-mcp-endpoint",
                                    endpoint.clone(),
                                    "MCP endpoint copied",
                                    cx,
                                )),
                        ),
                )
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Port"),
                        )
                        .child(gpui::div().flex_1())
                        .child({
                            let mut input = gpui::div()
                                .id("mcp-port-input")
                                .w_20()
                                .flex()
                                .justify_center()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(surface_alt()))
                                .border_1()
                                .border_color(if port_focused {
                                    rgb(accent())
                                } else {
                                    rgb(border())
                                })
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .on_key_down(cx.listener(
                                    |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                                        if state.mcp_port_edit.is_none() {
                                            state.mcp_port_edit =
                                                Some(state.settings.mcp_port.to_string());
                                        }
                                        let key = ev.keystroke.key.clone();
                                        let ch = ev.keystroke.key_char.clone();
                                        match key.as_str() {
                                            "escape" => state.mcp_port_edit = None,
                                            "enter" => state.apply_mcp_port(cx),
                                            "backspace" => {
                                                if let Some(buf) = state.mcp_port_edit.as_mut() {
                                                    buf.pop();
                                                }
                                            }
                                            _ if !ev.keystroke.modifiers.control
                                                && !ev.keystroke.modifiers.alt =>
                                            {
                                                if let Some(t) = ch {
                                                    if let Some(buf) =
                                                        state.mcp_port_edit.as_mut()
                                                    {
                                                        for c in t.chars() {
                                                            if c.is_ascii_digit()
                                                                && buf.len() < 5
                                                            {
                                                                buf.push(c);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                        cx.notify();
                                    },
                                ))
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::MouseDownEvent,
                                         w: &mut gpui::Window,
                                         cx| {
                                            if state.mcp_port_edit.is_none() {
                                                state.mcp_port_edit = Some(
                                                    state.settings.mcp_port.to_string(),
                                                );
                                            }
                                            let h = state
                                                .mcp_port_focus
                                                .get_or_insert_with(|| cx.focus_handle())
                                                .clone();
                                            h.focus(w);
                                            cx.notify();
                                        },
                                    ),
                                )
                                .child(
                                    self.mcp_port_edit
                                        .clone()
                                        .unwrap_or_else(|| self.settings.mcp_port.to_string()),
                                );
                            if let Some(h) = &self.mcp_port_focus {
                                input = input.track_focus(h);
                            }
                            input
                        })
                        .child(
                            gpui::div()
                                .id("mcp-port-apply")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(cta()))
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(cta_text()))
                                .hover(|s| s.bg(rgb(cta_hover())))
                                .on_click(cx.listener(
                                    |state: &mut Self, _ev, _w, cx| {
                                        state.apply_mcp_port(cx);
                                    },
                                ))
                                .child("Apply"),
                        ),
                )
                .child(gpui::div().h(px(1.)).bg(rgb(border())))
                .child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .child("ADD TO YOUR AI CLIENT"),
                );

            if let McpStatus::Error(e) = &self.mcp_status {
                mcp_card = mcp_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(red()))
                        .child(e.clone()),
                );
                mcp_card = mcp_card.child(
                    gpui::div()
                        .id("mcp-retry")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .text_sm()
                        .text_color(rgb(accent()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                let (status, server) =
                                    start_mcp_server(state.settings.mcp_port);
                                let (kind, message) = match &status {
                                    McpStatus::Listening => {
                                        (ToastKind::Info, "MCP server started")
                                    }
                                    McpStatus::Error(_) => {
                                        (ToastKind::Error, "MCP server could not start")
                                    }
                                };
                                state.mcp_status = status;
                                state.mcp_server = server;
                                state.toast(kind, message, cx);
                                cx.notify();
                            },
                        ))
                        .child("Retry"),
                );
            }

            let clients_left = gpui::div()
                .flex()
                .flex_col()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(self.mcp_client_row(
                    "OpenCode",
                    "CLI command",
                    "copy-mcp-opencode",
                    opencode_mcp_command(mcp_port),
                    "OpenCode command copied",
                    cx,
                ))
                .child(self.mcp_client_row(
                    "Claude Code",
                    "CLI command",
                    "copy-mcp-claude",
                    claude_mcp_command(mcp_port),
                    "Claude Code command copied",
                    cx,
                ))
                .child(self.mcp_client_row(
                    "Antigravity",
                    "merge into mcp_config.json",
                    "copy-mcp-antigravity",
                    antigravity_mcp_config(mcp_port),
                    "Antigravity config copied",
                    cx,
                ));

            let clients_right = gpui::div()
                .flex()
                .flex_col()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(self.mcp_client_row(
                    "ChatGPT / Codex",
                    "merge into config.toml",
                    "copy-mcp-codex",
                    codex_mcp_config(mcp_port),
                    "Codex config copied",
                    cx,
                ))
                .child(self.mcp_client_row(
                    "Other MCP clients",
                    "generic JSON",
                    "copy-mcp-generic",
                    generic_mcp_config(mcp_port),
                    "Generic MCP config copied",
                    cx,
                ));

            mcp_card = mcp_card
                .child(
                    gpui::div()
                        .flex()
                        .gap_6()
                        .w_full()
                        .min_w_0()
                        .child(clients_left)
                        .child(clients_right),
                )
                .child(
                    gpui::div()
                        .w_full()
                        .min_w_0()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Local-only. Translation tools write the project cache. The server starts with Mima and stops when Mima quits; changing the port restarts it."),
                );

            let mut settings_nav = gpui::div()
                .id("settings-nav")
                .flex()
                .flex_col()
                .gap_1()
                .w(px(210.))
                .flex_shrink_0();

            let tabs = [
                (SettingsTab::Ai, "✦", "AI Engine"),
                (SettingsTab::Translation, "⇄", "Translation"),
                (SettingsTab::Appearance, "◐", "Appearance"),
                (SettingsTab::Storage, "▤", "Storage"),
                (SettingsTab::Mcp, "⚡", "MCP Server"),
            ];
            for (index, (tab, icon, label)) in tabs.iter().copied().enumerate() {
                let selected = self.settings_tab == tab;
                settings_nav = settings_nav.child(
                    gpui::div()
                        .id(("settings-tab", index))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(if selected { rgb(surface_alt()) } else { rgb(surface()) })
                        .border_1()
                        .border_color(if selected { rgb(border()) } else { rgb(surface()) })
                        .text_sm()
                        .font_weight(if selected {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if selected {
                            rgb(text_primary())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                state.settings_tab = tab;
                                cx.notify();
                            },
                        ))
                        .child(
                            gpui::div()
                                .w_5()
                                .text_center()
                                .text_color(if selected {
                                    rgb(accent())
                                } else {
                                    rgb(text_faint())
                                })
                                .child(icon),
                        )
                        .child(label),
                );
            }

            let selected_card = match self.settings_tab {
                SettingsTab::Ai => ai_card,
                SettingsTab::Translation => tr_card,
                SettingsTab::Appearance => theme_card,
                SettingsTab::Storage => storage_card,
                SettingsTab::Mcp => mcp_card,
            };

            let settings_content = gpui::div()
                .id("settings-content")
                .flex()
                .flex_col()
                .gap_4()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .pr_2()
                .child(selected_card);

            settings_view = settings_view.child(
                gpui::div()
                    .flex()
                    .gap_6()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(settings_nav)
                    .child(settings_content),
            );
            content = content.child(settings_view);

        } else if self.active_nav == NavPage::SaveEditor || self.active_nav == NavPage::Cheats {
            // ── PLACEHOLDER VIEW ──
            let (icon, title) = if self.active_nav == NavPage::SaveEditor {
                ("🛠", "Save Editor")
            } else {
                ("🎮", "Cheats")
            };

            content = content.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .w_full()
                    .py_20()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .text_2xl()
                            .text_color(rgb(text_faint()))
                            .child(icon),
                    )
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child(title),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("Coming soon — this section is on the roadmap."),
                    ),
            );

        } else if !has_game || self.show_projects {
            // ── PROJECTS DASHBOARD VIEW ──
            // Header
            content = content.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .w_full()
                    .mb_4()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Projects"),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Each project translates one game, from Japanese or any of 30+ source languages."),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("new-project-btn")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .bg(rgb(cta()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .opacity(if self.loading { 0.5 } else { 1.0 })
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(|state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                state.new_project(w, cx);
                                cx.notify();
                            }))
                            .child("+ New Project"),
                    ),
            );

            if self.loading {
                // ── Loading card ──
                content = content.child(
                    gpui::div()
                        .id("loading-card")
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_4()
                        .w_full()
                        .py_16()
                        .bg(rgb(surface()))
                        .border_1()
                        .border_color(rgb(border()))
                        .rounded_lg()
                        .child(
                            gpui::div()
                                .w_3()
                                .h_3()
                                .rounded_full()
                                .bg(rgb(accent()))
                                .with_animation(
                                    "loading-pulse",
                                    gpui::Animation::new(std::time::Duration::from_millis(900))
                                        .repeat(),
                                    |el, delta| {
                                        let pulse = 1.0 - (2.0 * delta - 1.0).abs();
                                        el.opacity(0.25 + 0.75 * pulse)
                                    },
                                ),
                        )
                        .child(
                            gpui::div()
                                .text_lg()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .child("Loading project…"),
                        )
                        .child(
                            gpui::div()
                                .max_w(px(560.))
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .truncate()
                                .child(self.log_line.clone()),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child(
                                    "Scanning data files and extracting strings. \
                                     Large games can take a few seconds.",
                                ),
                        ),
                );
            } else if self.projects.is_empty() {
                // Empty state card — sized to content
                content = content.child(
                    gpui::div()
                        .id("empty-state")
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_4()
                        .w_full()
                        .py_16()
                        .bg(rgb(surface()))
                        .border_1()
                        .border_color(rgb(border()))
                        .rounded_lg()
                        .child(
                            gpui::div()
                                .text_xl()
                                .text_color(rgb(text_faint()))
                                .child("📁"),
                        )
                        .child(
                            gpui::div()
                                .text_lg()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_secondary()))
                                .child("No projects yet"),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("Click + New Project and pick a game folder to create your first project."),
                        ),
                );
            } else {
                // ── Real project cards ──
                let mut grid = gpui::div()
                    .id("project-grid")
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .w_full();

                for (pi, entry) in self.projects.iter().enumerate() {
                    let frac = if entry.strings > 0 {
                        entry.translated as f32 / entry.strings as f32
                    } else {
                        0.0
                    };
                    let engine_tag = if entry.engine.to_ascii_lowercase().contains("kirikiri") {
                        "KiriKiri"
                    } else if entry.engine.to_ascii_lowercase().contains("ren") {
                        "Ren'Py"
                    } else if entry.engine.contains("MZ") {
                        "MZ"
                    } else if entry.engine.contains("MV") {
                        "MV"
                    } else {
                        "—"
                    };

                    grid = grid.child(
                        gpui::div()
                            .id(("proj-card", pi))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .w_80()
                            .px_4()
                            .py_4()
                            .bg(rgb(surface()))
                            .border_1()
                            .border_color(rgb(border()))
                            .rounded_lg()
                            .hover(|s| s.border_color(rgb(accent())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    if state.menu.is_some() {
                                        return;
                                    }
                                    if let Some(e) = state.projects.get(pi) {
                                        let p = e.path.clone();
                                        state.open_path(PathBuf::from(p), cx);
                                        cx.notify();
                                    }
                                },
                            ))
                            .on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(
                                    move |state: &mut Self,
                                          ev: &gpui::MouseDownEvent,
                                          _w,
                                          cx| {
                                        let x: f32 = ev.position.x.into();
                                        let y: f32 = ev.position.y.into();
                                        state.menu = Some(ContextMenuState {
                                            target: MenuTarget::Project(pi),
                                            x,
                                            y,
                                            submenu_open: false,
                                        });
                                        cx.notify();
                                    },
                                ),
                            )
                            // Row 1: icon + title
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .w_full()
                                    .min_w_0()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("📁"),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_base()
                                            .cjk_font_for(&entry.name)
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(text_primary()))
                                            .child(entry.name.clone()),
                                    ),
                            )
                            // Row 2: path
                            .child(
                                gpui::div()
                                    .w_full()
                                    .text_sm()
                                    .text_color(rgb(text_faint()))
                                    .truncate()
                                    .child(entry.path.clone()),
                            )
                            // Row 3: engine tag + progress counter
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        gpui::div()
                                            .px_2()
                                            .bg(rgb(surface_alt()))
                                            .rounded_sm()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(rgb(text_secondary()))
                                            .child(engine_tag),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child(format!(
                                                "{} / {} strings",
                                                entry.translated, entry.strings
                                            )),
                                    ),
                            )
                            // Row 4: progress bar
                            .child(
                                gpui::div()
                                    .w_full()
                                    .h_1()
                                    .bg(rgb(surface_alt()))
                                    .rounded_full()
                                    .child(
                                        gpui::div()
                                            .w(gpui::relative(frac))
                                            .h_1()
                                            .bg(rgb(accent()))
                                            .rounded_full(),
                                    ),
                            ),
                    );
                }

                content = content.child(grid);
            }

        } else {
            // ── TRANSLATION EDITOR VIEW ──
            // Header
            let game_name = self
                .current_project_entry()
                .map(|p| p.name.clone())
                .or_else(|| {
                    self.game_path.as_ref().and_then(|p| {
                        PathBuf::from(p)
                            .parent()
                            .and_then(|pp| pp.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                    })
                })
                .unwrap_or_else(|| "Project".into());

            let mut header = gpui::div()
                .flex()
                .items_center()
                .w_full()
                .mb_4()
                // leave the project → back to the projects list
                .child(
                    gpui::div()
                        .id("back-projects-btn")
                        .flex()
                        .items_center()
                        .gap_1()
                        .mr_4()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.show_projects = true;
                                cx.notify();
                            },
                        ))
                        .child("← All projects"),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .max_w(px(640.))
                                .text_2xl()
                                .cjk_font_for(&game_name)
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .truncate()
                                .child(game_name),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .px_2()
                                        .py_0()
                                        .bg(rgb(surface_alt()))
                                        .rounded_sm()
                                        .text_color(rgb(text_secondary()))
                                        .child(if self.engine_label.contains("MZ") { "MZ" } else if self.engine_label.contains("MV") { "MV" } else { "—" }),
                                )
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .px_2()
                                        .py_0()
                                        .bg(rgb(surface_alt()))
                                        .rounded_sm()
                                        .text_color(rgb(text_secondary()))
                                        .child(lang_code(&self.effective_target_lang())),
                                )
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .text_color(rgb(text_faint()))
                                        .child(format!("{translated} / {total} strings translated")),
                                ),
                        ),
                );

            header = header.child(gpui::div().flex_1());

            // Glossary button — opens the per-project term list
            header = header.child(
                gpui::div()
                    .id("glossary-btn")
                    .flex()
                    .items_center()
                    .gap_2()
                    .mr_2()
                    .px_3()
                    .py_2()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.active_nav = NavPage::Glossary;
                            cx.notify();
                        },
                    ))
                    .child(format!("📖 Glossary · {}", self.glossary.entries.len())),
            );

            // Per-project settings: languages, style, name.
            header = header.child(
                gpui::div()
                    .id("project-settings-btn")
                    .flex()
                    .items_center()
                    .justify_center()
                    .mr_2()
                    .w_9()
                    .py_2()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            state.open_project_settings(w, cx);
                        },
                    ))
                    .child("⚙"),
            );

            // Translate split button: main action + options menu
            if !self.ai_running
                && self.mcp_job.is_none()
                && !self.external_translation_running()
            {
                header = header.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            gpui::div()
                                .id("translate-btn")
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_4()
                                .py_2()
                                .bg(rgb(cta()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(cta_text()))
                                .hover(|s| s.bg(rgb(cta_hover())))
                                .on_click(cx.listener(
                                    |state: &mut Self,
                                     _ev: &gpui::ClickEvent,
                                     _w,
                                     cx| {
                                        state.translate_section(cx);
                                    },
                                ))
                                .child(format!(
                                    "⚡ Translate: {}",
                                    self.selected_file.clone().unwrap_or_default()
                                )),
                        )
                        .child(
                            gpui::div()
                                .id("translate-menu-btn")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w_7()
                                .py_2()
                                .bg(rgb(cta()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(cta_text()))
                                .hover(|s| s.bg(rgb(cta_hover())))
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(
                                        |state: &mut Self,
                                         ev: &gpui::MouseDownEvent,
                                         _w,
                                         cx| {
                                            let x: f32 = ev.position.x.into();
                                            let y: f32 = ev.position.y.into();
                                            state.menu = Some(ContextMenuState {
                                                target: MenuTarget::TranslateButton,
                                                x,
                                                y,
                                                submenu_open: false,
                                            });
                                            cx.notify();
                                        },
                                    ),
                                )
                                .child("▾"),
                        ),
                );
            } else if let Some(job) = self.mcp_job.clone() {
                header = header.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(job.text()),
                        )
                        .child(
                            gpui::div()
                                .id("mcp-cancel-btn")
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(red()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self,
                                     _ev: &gpui::ClickEvent,
                                     _w,
                                     cx| {
                                        state.cancel_mcp_translation(cx);
                                    },
                                ))
                                .child("⏹ Cancel"),
                        ),
                );
            } else if self.external_translation_running() {
                header = header.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("⚡ MCP translation running…"),
                        ),
                );
            } else {
                header = header.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(self.ai_status_text()),
                        )
                        .child(
                            gpui::div()
                                .id("ai-pause-btn")
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self,
                                     _ev: &gpui::ClickEvent,
                                     _w,
                                     cx| {
                                        if let Some(c) = &state.ai_control {
                                            if state.ai_paused {
                                                c.resume();
                                                state.ai_paused = false;
                                                if let Some(paused_at) =
                                                    state.ai_paused_at.take()
                                                {
                                                    state.ai_paused_total +=
                                                        paused_at.elapsed();
                                                }
                                                state.recompute_eta();
                                            } else {
                                                c.pause();
                                                state.ai_paused = true;
                                                state.ai_paused_at =
                                                    Some(std::time::Instant::now());
                                            }
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(if self.ai_paused { "▶ Resume" } else { "⏸ Pause" }),
                        )
                        .child(
                            gpui::div()
                                .id("ai-cancel-btn")
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(red()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self,
                                     _ev: &gpui::ClickEvent,
                                     _w,
                                     cx| {
                                        if let Some(c) = &state.ai_control {
                                            c.cancel();
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child("✕ Cancel"),
                        ),
                );
            }

            content = content.child(header);

            // Body: sidebar + table
            let mut body = gpui::div().flex().flex_1().min_h_0().w_full().gap_4();

            // ── sidebar ──
            let search_active = !self.search_query.trim().is_empty();
            let search_focused = self
                .search_focus
                .as_ref()
                .map(|h| h.is_focused(&*w))
                .unwrap_or(false);
            let translated_of = |idx: usize, table: &mima_core::StringTable| {
                !table.strings[idx]
                    .translation
                    .as_deref()
                    .unwrap_or("")
                    .is_empty()
            };

            // (file, count, done) rows for the list.
            let mut rows: Vec<(String, usize, usize)> = match self.table.as_ref() {
                Some(table) => {
                    if search_active {
                        self.search_hits
                            .iter()
                            .map(|(f, v)| {
                                let done = v
                                    .iter()
                                    .filter(|&&i| translated_of(i, table))
                                    .count();
                                (f.clone(), v.len(), done)
                            })
                            .collect()
                    } else {
                        self.groups
                            .iter()
                            .map(|(f, v)| {
                                let done = v
                                    .iter()
                                    .filter(|&&i| translated_of(i, table))
                                    .count();
                                (f.clone(), v.len(), done)
                            })
                            .collect()
                    }
                }
                None => Vec::new(),
            };
            rows.sort_by(|a, b| a.0.cmp(&b.0));

            let files = std::sync::Arc::new(rows);
            let files_weak = cx.entity().downgrade();
            let mut sidebar = gpui::div()
                .flex()
                .flex_col()
                .w_56()
                .min_h_0()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .overflow_hidden();

            // Strings / Images section switcher — its own divider above the
            // search field and file tree.
            let mut tab_strip = gpui::div()
                .id("project-tab-strip")
                .flex()
                .w_full()
                .gap_1()
                .px_2()
                .py_2()
                .bg(rgb(surface()))
                .border_b_1()
                .border_color(rgb(border()));
            for (index, (tab, label)) in [
                (ProjectTab::Strings, "Strings"),
                (ProjectTab::Images, "Images"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = self.project_tab == tab;
                tab_strip = tab_strip.child(
                    gpui::div()
                        .id(("project-tab", index))
                        .flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(if active {
                            rgb(border())
                        } else {
                            rgb(surface())
                        })
                        .bg(if active {
                            rgb(surface_alt())
                        } else {
                            rgb(surface())
                        })
                        .text_sm()
                        .font_weight(if active {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if active {
                            rgb(text_primary())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, w, cx| {
                                state.set_project_tab(tab, cx);
                                if tab == ProjectTab::Images {
                                    state.image_view_focus.focus(w);
                                }
                                cx.notify();
                            },
                        ))
                        .child(label),
                );
            }
            sidebar = sidebar.child(tab_strip);

            if self.project_tab == ProjectTab::Images {
                sidebar = sidebar.child(self.render_images_sidebar(cx));
            } else {
            // Search box
            let mut search_box = gpui::div()
                .id("search-box")
                .flex()
                .items_center()
                .gap_1()
                .mx_3()
                .mt_3()
                .mb_1()
                .px_2()
                .py_1()
                .bg(rgb(surface_alt()))
                .overflow_hidden()
                .border_1()
                .border_color(if search_focused {
                    rgb(accent())
                } else {
                    rgb(border())
                })
                .rounded_md()
                .on_key_down(cx.listener(
                    |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                        let key = ev.keystroke.key.clone();
                        let ch = ev.keystroke.key_char.clone();
                        let ctrl = ev.keystroke.modifiers.control
                            || ev.keystroke.modifiers.platform;
                        if ctrl && key == "a" {
                            state.search_sel_all = !state.search_query.is_empty();
                        } else if ctrl && key == "c" {
                            if !state.search_query.is_empty() {
                                cx.write_to_clipboard(
                                    gpui::ClipboardItem::new_string(
                                        state.search_query.clone(),
                                    ),
                                );
                            }
                        } else if ctrl && key == "x" {
                            if !state.search_query.is_empty() {
                                cx.write_to_clipboard(
                                    gpui::ClipboardItem::new_string(
                                        state.search_query.clone(),
                                    ),
                                );
                                state.search_query.clear();
                                state.search_sel_all = false;
                                state.run_search();
                            }
                        } else if ctrl && key == "v" {
                            if let Some(text) =
                                cx.read_from_clipboard().and_then(|i| i.text())
                            {
                                if state.search_sel_all {
                                    state.search_query.clear();
                                    state.search_sel_all = false;
                                }
                                for c in text.chars() {
                                    if !c.is_control() {
                                        state.search_query.push(c);
                                    }
                                }
                                state.run_search();
                            }
                        } else {
                            match key.as_str() {
                                "escape" => state.clear_search(),
                                "backspace" => {
                                    if state.search_sel_all {
                                        state.search_query.clear();
                                        state.search_sel_all = false;
                                    } else {
                                        state.search_query.pop();
                                    }
                                    state.run_search();
                                }
                                _ if !ctrl && !ev.keystroke.modifiers.alt => {
                                    if let Some(t) = ch {
                                        if state.search_sel_all {
                                            state.search_query.clear();
                                            state.search_sel_all = false;
                                        }
                                        for c in t.chars() {
                                            if !c.is_control() {
                                                state.search_query.push(c);
                                            }
                                        }
                                        state.run_search();
                                    }
                                }
                                _ => {}
                            }
                        }
                        cx.notify();
                    },
                ))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(
                        |state: &mut Self,
                         _ev: &gpui::MouseDownEvent,
                         w: &mut gpui::Window,
                         cx| {
                            let h = state
                                .search_focus
                                .get_or_insert_with(|| cx.focus_handle())
                                .clone();
                            h.focus(w);
                            cx.notify();
                        },
                    ),
                )
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("🔍"),
                )
                .child({
                    let mut text_row = gpui::div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_sm();
                    if search_active {
                        if self.search_sel_all {
                            text_row = text_row.child(
                                gpui::div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(gpui::rgba((accent() << 8) | 0x55))
                                    .text_color(rgb(text_primary()))
                                    .truncate()
                                    .child(self.search_query.clone()),
                            );
                        } else {
                            text_row = text_row.child(
                                gpui::div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(text_primary()))
                                    .child(self.search_query.clone()),
                            );
                            if search_focused {
                                text_row = text_row.child(
                                    gpui::div()
                                        .w(px(1.5))
                                        .h_4()
                                        .bg(rgb(accent())),
                                );
                            }
                        }
                    } else {
                        if search_focused {
                            text_row = text_row.child(
                                gpui::div()
                                    .w(px(1.5))
                                    .h_4()
                                    .bg(rgb(accent())),
                            );
                        }
                        text_row = text_row.child(
                            gpui::div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(text_faint()))
                                .child("Search text…"),
                        );
                    }
                    text_row
                });
            if search_active {
                search_box = search_box.child(
                    gpui::div()
                        .id("search-clear")
                        .px_1()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .hover(|s| s.text_color(rgb(text_primary())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.clear_search();
                                cx.notify();
                            },
                        ))
                        .child("✕"),
                );
            }
            if let Some(h) = &self.search_focus {
                search_box = search_box.track_focus(h);
            }
            sidebar = sidebar.child(search_box);

            sidebar = sidebar.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child(if search_active {
                        format!("RESULTS · {} files", self.search_hits.len())
                    } else {
                        "FILES".to_string()
                    }),
            );

            if search_active && self.search_hits.is_empty() {
                sidebar = sidebar.child(
                    gpui::div()
                        .px_4()
                        .py_2()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("No matches"),
                );
            }

            // Virtualized file list — same trick as the strings table.
            let list = gpui::uniform_list(
                    "files-list",
                    files.len(),
                    move |range, _w, cx: &mut App| {
                        let files = files.clone();
                        let weak = files_weak.clone();
                        let Some(entity) = weak.upgrade() else {
                            return Vec::new();
                        };
                        let state = entity.read(cx);

                        range
                            .map(|fi| {
                                let file = &files[fi].0;
                                let count = files[fi].1;
                                let done = files[fi].2;
                                let selected =
                                    state.selected_file.as_deref() == Some(file.as_str());

                                let (bg, tc) = if selected {
                                    (rgb(surface_alt()), rgb(text_primary()))
                                } else {
                                    (rgb(surface()), rgb(text_secondary()))
                                };

                                let badge = if done == count && count > 0 {
                                    rgb(green())
                                } else if done > 0 {
                                    rgb(yellow())
                                } else {
                                    rgb(text_faint())
                                };

                                let click_entity = weak.clone();
                                let f = file.clone();
                                gpui::div()
                                    .id(("sb-file", fi))
                                    .flex()
                                    .items_center()
                                    .h(px(32.))
                                    .w_full()
                                    .min_w_0()
                                    .px_4()
                                    .gap_2()
                                    .bg(bg)
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_click(
                                        move |_ev: &gpui::ClickEvent,
                                              _w: &mut gpui::Window,
                                              cx: &mut App| {
                                            let _ = click_entity.update(
                                                cx,
                                                |state: &mut AppState,
                                                 cx: &mut gpui::Context<AppState>| {
                                                    if state.menu.is_some() {
                                                        return;
                                                    }
                                                    state.commit_edit(cx);
                                                    state.selected_range = None;
                                                    state.selection_anchor = None;
                                                    state.selected_file = Some(f.clone());
                                                    cx.notify();
                                                },
                                            );
                                        },
                                    )
                                    .child(gpui::div().w_2().h_2().rounded_full().bg(badge))
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .text_color(tc)
                                            .child(
                                                file.strip_suffix(".json")
                                                    .unwrap_or(file)
                                                    .to_string(),
                                            ),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child(format!("{done}/{count}")),
                                    )
                            })
                            .collect()
                    },
                )
                .w_full()
                .h_full()
                .track_scroll(self.files_scroll.clone());
            let mut files_wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
            if let Some(geom) = scrollbar_geom(&self.files_scroll) {
                files_wrap = files_wrap.child(scrollbar_overlay(
                    geom,
                    self.files_scroll.clone(),
                    ScrollTarget::Files,
                    cx.entity().downgrade(),
                    self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Files),
                ));
            }
            sidebar = sidebar.child(files_wrap);
            }

            body = body.child(sidebar);

            if self.project_tab == ProjectTab::Images {
                body = body.child(self.render_images_panel(cx));
                content = content.child(body);
            } else {
            // ── strings table ──
            let visible = match &self.sim_rows {
                Some(rows) => rows.clone(),
                None => self.visible_strings(),
            };

            let mut table_div = gpui::div()
                .id("table-panel")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .overflow_hidden();

            // table header — proper widths
            table_div = table_div.child(
                gpui::div()
                    .flex()
                    .px_4()
                    .py_3()
                    .gap_4()
                    .bg(rgb(surface()))
                    .border_b_1()
                    .border_color(rgb(border()))
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Source"),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Translation — click to edit"),
                    )
                    .child(
                        gpui::div()
                            .w_16()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Status"),
                    ),
            );

            // Rows are virtualized: uniform_list only renders the visible
            // window, so switching between huge files is instant.
            let rows = std::sync::Arc::new(visible);
            let weak = cx.entity().downgrade();
            let list = gpui::uniform_list(
                    "strings-list",
                    rows.len(),
                    move |range, _window, cx: &mut App| {
                        let prof = std::env::var_os("MIMA_PROFILE").is_some();
                        let prof_start = prof.then(std::time::Instant::now);
                        if prof {
                            prof_frame_tick();
                        }
                        let rows = rows.clone();
                        let weak = weak.clone();
                        let Some(entity) = weak.upgrade() else {
                            return Vec::new();
                        };
                        let state = entity.read(cx);
                        let Some(table) = state.table.as_ref() else {
                            return Vec::new();
                        };

                        let plain = std::env::var("MIMA_SIM_PLAIN").is_ok();
                        let nl_repl = if std::env::var("MIMA_SIM_NOGLYPH").is_ok() {
                            "  "
                        } else {
                            " ⏎ "
                        };
                        let items: Vec<_> = range
                            .map(|i| {
                                let idx = rows[i];
                                let row = &table.strings[idx];
                                let is_done =
                                    !row.translation.as_deref().unwrap_or("").is_empty();
                                let sel = state.selected_string == Some(idx);
                                let (status_color, status_text) = if is_done {
                                    if row.origin == mima_core::model::Origin::Edited {
                                        (rgb(accent()), "✎")
                                    } else {
                                        (rgb(green()), "✓")
                                    }
                                } else if !row.problems.is_empty() {
                                    (rgb(yellow()), "⚠")
                                } else {
                                    (rgb(red()), "○")
                                };

                                let src: String = if plain {
                                    "PLACEHOLDER SOURCE TEXT".to_string()
                                } else {
                                    clip_row_text(&row.source, nl_repl)
                                };
                                let tr: String = if plain {
                                    "PLACEHOLDER TRANSLATION".to_string()
                                } else if is_done {
                                    clip_row_text(
                                        row.translation.as_deref().unwrap_or(""),
                                        nl_repl,
                                    )
                                } else {
                                    "—".to_string()
                                };

                                let in_range = state
                                    .selected_range
                                    .map(|(a, b)| idx >= a && idx <= b)
                                    .unwrap_or(false);
                                let row_bg: gpui::Background = if in_range {
                                    gpui::rgba((accent() << 8) | 0x55).into()
                                } else if sel {
                                    rgb(surface_alt()).into()
                                } else {
                                    rgb(surface()).into()
                                };
                                let click_entity = weak.clone();
                                gpui::div()
                                    .id(("str", idx))
                                    .flex()
                                    .items_center()
                                    .h(px(34.))
                                    .w_full()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .px_4()
                                    .gap_4()
                                    .bg(row_bg)
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_mouse_down(
                                        gpui::MouseButton::Left,
                                        move |ev: &gpui::MouseDownEvent,
                                              _w: &mut gpui::Window,
                                              cx: &mut App| {
                                            let shift = ev.modifiers.shift;
                                            let _ = click_entity.update(
                                                cx,
                                                |state: &mut AppState,
                                                 cx: &mut gpui::Context<AppState>| {
                                                    if state.menu.is_some() {
                                                        return;
                                                    }
                                                    if shift {
                                                        let anchor =
                                                            state.selection_anchor.unwrap_or(idx);
                                                        let (a, b) = if anchor <= idx {
                                                            (anchor, idx)
                                                        } else {
                                                            (idx, anchor)
                                                        };
                                                        state.selected_range = Some((a, b));
                                                    } else {
                                                        state.selection_anchor = Some(idx);
                                                        state.selected_range = None;
                                                    }
                                                    state.selected_string = Some(idx);
                                                    cx.notify();
                                                },
                                            );
                                        },
                                    )
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        {
                                            let menu_weak = weak.clone();
                                            move |ev: &gpui::MouseDownEvent,
                                                  _w: &mut gpui::Window,
                                                  cx: &mut App| {
                                                let x: f32 = ev.position.x.into();
                                                let y: f32 = ev.position.y.into();
                                                let _ = menu_weak.update(
                                                    cx,
                                                    |state: &mut AppState,
                                                     cx: &mut gpui::Context<AppState>| {
                                                        let target = match state.selected_range {
                                                            Some((a, b))
                                                                if idx >= a && idx <= b =>
                                                            {
                                                                MenuTarget::StringRange(a, b)
                                                            }
                                                            _ => MenuTarget::String(idx),
                                                        };
                                                        state.menu = Some(ContextMenuState {
                                                            target,
                                                            x,
                                                            y,
                                                            submenu_open: false,
                                                        });
                                                        cx.notify();
                                                    },
                                                );
                                            }
                                        },
                                    )
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .cjk_font_for(&src)
                                            .text_color(rgb(text_secondary()))
                                            .child(src),
                                    )
                                    .child({
                                        let click_weak = weak.clone();
                                        gpui::div()
                                            .id(("tr", idx))
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .cjk_font_for(&tr)
                                            .text_color(if is_done {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_faint())
                                            })
                                            .hover(|s| s.bg(rgb(surface_alt())))
                                            .on_click(
                                                move |_ev: &gpui::ClickEvent,
                                                      w: &mut gpui::Window,
                                                      cx: &mut App| {
                                                    let handle = click_weak.update(
                                                        cx,
                                                        |state: &mut AppState,
                                                         cx: &mut gpui::Context<AppState>| {
                                                            if state.menu.is_some() {
                                                                return None;
                                                            }
                                                            state.commit_edit(cx);
                                                            let current = state
                                                                .table
                                                                .as_ref()
                                                                .and_then(|t| {
                                                                    t.strings.get(idx)
                                                                })
                                                                .and_then(|s| {
                                                                    s.translation.clone()
                                                                })
                                                                .unwrap_or_default();
                                                            let cursor =
                                                                current.chars().count();
                                                            state.editing =
                                                                Some(EditState::new(
                                                                    idx,
                                                                    current,
                                                                    cursor,
                                                                ));
                                                            let h = state
                                                                .edit_focus
                                                                .get_or_insert_with(|| {
                                                                    cx.focus_handle()
                                                                })
                                                                .clone();
                                                            cx.notify();
                                                            Some(h)
                                                        },
                                                    );
                                                    if let Ok(Some(h)) = handle {
                                                        h.focus(w);
                                                    }
                                                },
                                            )
                                            .child(tr)
                                    })
                                    .child(
                                        gpui::div()
                                            .w_16()
                                            .text_sm()
                                            .text_color(status_color)
                                            .child(status_text),
                                    )
                            })
                            .collect();

                        if let Some(t0) = prof_start {
                            prof_frame_done(t0);
                        }
                        items
                    },
                )
                .w_full()
                .h_full()
                .track_scroll(self.table_scroll.clone());
            let mut strings_wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
            if let Some(geom) = scrollbar_geom(&self.table_scroll) {
                strings_wrap = strings_wrap.child(scrollbar_overlay(
                    geom,
                    self.table_scroll.clone(),
                    ScrollTarget::Table,
                    cx.entity().downgrade(),
                    self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Table),
                ));
            }
            table_div = table_div.child(strings_wrap);

            // Right column: optional editor panel above the table.
            let mut right = gpui::div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .gap_3();

            if let Some(edit) = self.editing.as_ref() {
                let buffer = edit.buffer.clone();
                let cursor = edit.cursor.min(buffer.chars().count());
                let lines: Vec<String> =
                    buffer.split('\n').map(|s| s.to_string()).collect();
                let line_count = lines.len().max(1);
                let line_h = 22.0f32;
                let content_h = (line_count as f32) * line_h + 8.0;

                // Caret line/column.
                let mut caret_line = 0usize;
                let mut caret_col = 0usize;
                for (i, ch) in buffer.chars().enumerate() {
                    if i == cursor {
                        break;
                    }
                    if ch == '\n' {
                        caret_line += 1;
                        caret_col = 0;
                    } else {
                        caret_col += 1;
                    }
                }
                let font_family = if needs_cjk_font(&buffer) {
                    UI_FONT
                } else {
                    ".SystemUIFont"
                };

                let paint_lines = lines.clone();
                let paint_sel = selection_range(edit);
                let bounds_for_paint = self.edit_area_bounds.clone();
                let canvas = gpui::canvas(
                    move |bounds, _w, _cx| {
                        bounds_for_paint.set(Some(bounds));
                    },
                    move |bounds, _t, w, _cx| {
                        let font_size = px(14.);
                        let color = gpui::Hsla::from(rgb(text_primary()));
                        let caret_bg: gpui::Background = rgb(accent()).into();
                        let font = gpui::font(font_family);
                        let line_height = gpui::px(line_h);
                        let sel_bg: gpui::Background =
                            gpui::rgba((accent() << 8) | 0x55).into();
                        let mut line_char_start = 0usize;
                        for (i, text) in paint_lines.iter().enumerate() {
                            let origin = bounds.origin
                                + gpui::point(px(0.), px(i as f32 * line_h));
                            let mut caret_x = gpui::px(0.);
                            let mut text_top = gpui::px(2.);
                            if !text.is_empty() {
                                let runs = [gpui::TextRun {
                                    len: text.len(),
                                    font: font.clone(),
                                    color,
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                }];
                                let layout = w.text_system().layout_line(
                                    text,
                                    font_size,
                                    &runs,
                                    None,
                                );
                                // Match GPUI's text painting: glyphs are placed
                                // on a baseline centred in the line box.
                                let padding_top =
                                    (line_height - layout.ascent - layout.descent) / 2.;
                                text_top = padding_top;

                                // Selection highlight behind the glyphs.
                                if let Some((ss, se)) = paint_sel {
                                    let line_chars = text.chars().count();
                                    let line_end = line_char_start + line_chars;
                                    if se > line_char_start && ss < line_end {
                                        let s_col = ss
                                            .saturating_sub(line_char_start)
                                            .min(line_chars);
                                        let e_col = se
                                            .saturating_sub(line_char_start)
                                            .min(line_chars);
                                        let byte_of = |col: usize| {
                                            text.char_indices()
                                                .nth(col)
                                                .map(|(b, _)| b)
                                                .unwrap_or(text.len())
                                        };
                                        let sx = layout.x_for_index(byte_of(s_col));
                                        let ex = if se > line_end {
                                            layout.width
                                        } else {
                                            layout.x_for_index(byte_of(e_col))
                                        };
                                        if ex > sx {
                                            w.paint_quad(gpui::PaintQuad {
                                                bounds: gpui::Bounds::new(
                                                    origin
                                                        + gpui::point(sx, text_top),
                                                    gpui::size(
                                                        ex - sx,
                                                        px(line_h - 4.),
                                                    ),
                                                ),
                                                corner_radii: gpui::Corners::default(),
                                                background: sel_bg,
                                                border_widths: gpui::Edges::default(),
                                                border_color: gpui::Hsla::transparent_black(),
                                                border_style: gpui::BorderStyle::default(),
                                            });
                                        }
                                    }
                                }

                                let baseline = origin
                                    + gpui::point(px(0.), padding_top + layout.ascent);
                                for run in &layout.runs {
                                    for g in &run.glyphs {
                                        let _ = w.paint_glyph(
                                            baseline + g.position,
                                            run.font_id,
                                            g.id,
                                            font_size,
                                            color,
                                        );
                                    }
                                }
                                if i == caret_line {
                                    let byte = text
                                        .char_indices()
                                        .nth(caret_col)
                                        .map(|(b, _)| b)
                                        .unwrap_or(text.len());
                                    caret_x = layout.x_for_index(byte);
                                }
                            }
                            line_char_start += text.chars().count() + 1;
                            if i == caret_line {
                                w.paint_quad(gpui::PaintQuad {
                                    bounds: gpui::Bounds::new(
                                        origin + gpui::point(caret_x, text_top),
                                        gpui::size(
                                            px(1.5),
                                            px(line_h - 4.).max(px(8.)),
                                        ),
                                    ),
                                    corner_radii: gpui::Corners::default(),
                                    background: caret_bg,
                                    border_widths: gpui::Edges::default(),
                                    border_color: gpui::Hsla::transparent_black(),
                                    border_style: gpui::BorderStyle::default(),
                                });
                            }
                        }
                    },
                );

                let click_weak = cx.entity().downgrade();
                let click_lines = lines.clone();
                let click_bounds = self.edit_area_bounds.clone();
                let move_weak = cx.entity().downgrade();
                let move_lines = lines.clone();
                let move_bounds = self.edit_area_bounds.clone();
                let up_weak = cx.entity().downgrade();
                let edit_content = gpui::div()
                    .id("edit-content")
                    .w_full()
                    .h(px(content_h))
                    .child(canvas.w_full().h_full())
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        move |ev: &gpui::MouseDownEvent,
                              w: &mut gpui::Window,
                              cx: &mut App| {
                            let Some(bounds) = click_bounds.get() else { return };
                            let idx = editor_index_for_pos(
                                w,
                                bounds,
                                &click_lines,
                                font_family,
                                ev.position,
                                line_h,
                            );
                            let handle = click_weak
                                .update(cx, |state: &mut AppState, cx| {
                                    if let Some(e) = state.editing.as_mut() {
                                        e.cursor = idx;
                                        e.anchor = Some(idx);
                                        e.dragging = true;
                                    }
                                    cx.notify();
                                    state.edit_focus.clone()
                                })
                                .ok()
                                .flatten();
                            if let Some(h) = handle {
                                h.focus(w);
                            }
                        },
                    )
                    .on_mouse_move(
                        move |ev: &gpui::MouseMoveEvent,
                              w: &mut gpui::Window,
                              cx: &mut App| {
                            let Some(bounds) = move_bounds.get() else { return };
                            let dragging = move_weak
                                .update(cx, |state: &mut AppState, _cx| {
                                    state
                                        .editing
                                        .as_ref()
                                        .map(|e| e.dragging)
                                        .unwrap_or(false)
                                })
                                .unwrap_or(false);
                            if !dragging {
                                return;
                            }
                            let idx = editor_index_for_pos(
                                w,
                                bounds,
                                &move_lines,
                                font_family,
                                ev.position,
                                line_h,
                            );
                            let _ = move_weak.update(cx, |state: &mut AppState, cx| {
                                if let Some(e) = state.editing.as_mut() {
                                    e.cursor = idx;
                                    cx.notify();
                                }
                            });
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent,
                              _w: &mut gpui::Window,
                              cx: &mut App| {
                            let _ = up_weak.update(cx, |state: &mut AppState, cx| {
                                if let Some(e) = state.editing.as_mut() {
                                    e.dragging = false;
                                    if e.anchor == Some(e.cursor) {
                                        e.anchor = None;
                                    }
                                }
                                cx.notify();
                            });
                        },
                    );

                let source_preview: String = self
                    .table
                    .as_ref()
                    .and_then(|t| t.strings.get(edit.idx))
                    .map(|s| {
                        s.source
                            .replace('\n', " ⏎ ")
                            .chars()
                            .take(90)
                            .collect()
                    })
                    .unwrap_or_default();

                let key_weak = cx.entity().downgrade();
                let mut panel = gpui::div()
                    .id("edit-panel")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_full()
                    .px_4()
                    .py_3()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(accent()))
                    .rounded_lg()
                    .on_key_down(
                        move |ev: &gpui::KeyDownEvent,
                              _w: &mut gpui::Window,
                              cx: &mut App| {
                            let key = ev.keystroke.key.clone();
                            let ch = ev.keystroke.key_char.clone();
                            let ctrl = ev.keystroke.modifiers.control
                                || ev.keystroke.modifiers.platform;
                            let shift = ev.keystroke.modifiers.shift;
                            let _ = key_weak.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    if key == "escape" {
                                        state.editing = None;
                                        cx.notify();
                                        return;
                                    }
                                    if key == "enter" && ctrl {
                                        state.commit_edit(cx);
                                        cx.notify();
                                        return;
                                    }
                                    let Some(edit) = state.editing.as_mut() else {
                                        return;
                                    };

                                    // Undo / redo
                                    let is_undo = ctrl && !shift && key == "z";
                                    let is_redo = (ctrl && shift && key == "z")
                                        || (ctrl && key == "y");
                                    if is_undo || is_redo {
                                        if is_undo {
                                            if let Some((b, c)) = edit.undo.pop() {
                                                let cur = (
                                                    edit.buffer.clone(),
                                                    edit.cursor,
                                                );
                                                edit.redo.push(cur);
                                                edit.buffer = b;
                                                edit.cursor =
                                                    c.min(edit.buffer.chars().count());
                                            }
                                        } else if let Some((b, c)) = edit.redo.pop() {
                                            let cur =
                                                (edit.buffer.clone(), edit.cursor);
                                            edit.undo.push(cur);
                                            edit.buffer = b;
                                            edit.cursor =
                                                c.min(edit.buffer.chars().count());
                                        }
                                        cx.notify();
                                        return;
                                    }

                                    let before = (edit.buffer.clone(), edit.cursor);
                                    let moving = matches!(
                                        key.as_str(),
                                        "left" | "right" | "up" | "down" | "home"
                                            | "end"
                                    );

                                    // Select all
                                    if ctrl && key == "a" {
                                        edit.anchor = Some(0);
                                        edit.cursor =
                                            edit.buffer.chars().count();
                                        cx.notify();
                                        return;
                                    }
                                    // Copy / cut
                                    if ctrl && (key == "c" || key == "x") {
                                        if let Some((ss, se)) =
                                            selection_range(edit)
                                        {
                                            let txt: String = edit
                                                .buffer
                                                .chars()
                                                .skip(ss)
                                                .take(se - ss)
                                                .collect();
                                            if !txt.is_empty() {
                                                cx.write_to_clipboard(
                                                    gpui::ClipboardItem::new_string(
                                                        txt,
                                                    ),
                                                );
                                            }
                                            if key == "x" {
                                                let mut v: Vec<char> = edit
                                                    .buffer
                                                    .chars()
                                                    .collect();
                                                v.drain(ss..se);
                                                edit.buffer =
                                                    v.into_iter().collect();
                                                edit.cursor = ss;
                                                edit.anchor = None;
                                                edit.undo.push(before.clone());
                                                if edit.undo.len() > 200 {
                                                    edit.undo.remove(0);
                                                }
                                                edit.redo.clear();
                                            }
                                        }
                                        cx.notify();
                                        return;
                                    }
                                    // Plain left/right collapses the selection.
                                    if !shift
                                        && (key == "left" || key == "right")
                                    {
                                        if let Some((ss, se)) =
                                            selection_range(edit)
                                        {
                                            edit.cursor = if key == "left" {
                                                ss
                                            } else {
                                                se
                                            };
                                            edit.anchor = None;
                                            cx.notify();
                                            return;
                                        }
                                    }
                                    // Deleting a selection consumes the key.
                                    if (key == "backspace" || key == "delete")
                                        && selection_range(edit).is_some()
                                    {
                                        if let Some((ss, se)) =
                                            selection_range(edit)
                                        {
                                            let mut v: Vec<char> = edit
                                                .buffer
                                                .chars()
                                                .collect();
                                            v.drain(ss..se);
                                            edit.buffer =
                                                v.into_iter().collect();
                                            edit.cursor = ss;
                                            edit.anchor = None;
                                            edit.undo.push(before.clone());
                                            if edit.undo.len() > 200 {
                                                edit.undo.remove(0);
                                            }
                                            edit.redo.clear();
                                        }
                                        cx.notify();
                                        return;
                                    }
                                    // Typing or pasting replaces the selection.
                                    let text_input = (ctrl && key == "v")
                                        || (!ctrl && ch.is_some())
                                        || key == "enter";
                                    if text_input {
                                        if let Some((ss, se)) =
                                            selection_range(edit)
                                        {
                                            let mut v: Vec<char> = edit
                                                .buffer
                                                .chars()
                                                .collect();
                                            v.drain(ss..se);
                                            edit.buffer =
                                                v.into_iter().collect();
                                            edit.cursor = ss;
                                            edit.anchor = None;
                                        }
                                    }

                                    let mut chars: Vec<char> =
                                        edit.buffer.chars().collect();
                                    let mut cursor =
                                        edit.cursor.min(chars.len());
                                    match key.as_str() {
                                        "backspace" => {
                                            if ctrl {
                                                let start = word_left(&chars, cursor);
                                                chars.drain(start..cursor);
                                                cursor = start;
                                            } else if cursor > 0 {
                                                chars.remove(cursor - 1);
                                                cursor -= 1;
                                            }
                                        }
                                        "delete" => {
                                            if ctrl {
                                                let end = word_right(&chars, cursor);
                                                chars.drain(cursor..end);
                                            } else if cursor < chars.len() {
                                                chars.remove(cursor);
                                            }
                                        }
                                        "left" => {
                                            cursor = if ctrl {
                                                word_left(&chars, cursor)
                                            } else {
                                                cursor.saturating_sub(1)
                                            };
                                        }
                                        "right" => {
                                            cursor = if ctrl {
                                                word_right(&chars, cursor)
                                            } else if cursor < chars.len() {
                                                cursor + 1
                                            } else {
                                                cursor
                                            };
                                        }
                                        "up" | "down" => {
                                            let (line, col, _) =
                                                cursor_line_col(&chars, cursor);
                                            let target = if key == "up" {
                                                line.saturating_sub(1)
                                            } else {
                                                line + 1
                                            };
                                            let max_line = chars
                                                .iter()
                                                .filter(|c| **c == '\n')
                                                .count();
                                            if target <= max_line {
                                                let (st, en) =
                                                    line_start_end(&chars, target);
                                                cursor = (st + col).min(en);
                                            }
                                        }
                                        "home" => {
                                            if ctrl {
                                                cursor = 0;
                                            } else {
                                                let (_, _, start) =
                                                    cursor_line_col(&chars, cursor);
                                                cursor = start;
                                            }
                                        }
                                        "end" => {
                                            if ctrl {
                                                cursor = chars.len();
                                            } else {
                                                let (line, _, _) =
                                                    cursor_line_col(&chars, cursor);
                                                let (_, en) =
                                                    line_start_end(&chars, line);
                                                cursor = en;
                                            }
                                        }
                                        "enter" => {
                                            chars.insert(cursor, '\n');
                                            cursor += 1;
                                        }
                                        _ => {
                                            if ctrl && key == "v" {
                                                if let Some(text) = cx
                                                    .read_from_clipboard()
                                                    .and_then(|i| i.text())
                                                {
                                                    let text = text
                                                        .replace("\r\n", "\n")
                                                        .replace('\r', "\n");
                                                    for c in text.chars() {
                                                        if !c.is_control()
                                                            || c == '\n'
                                                        {
                                                            chars.insert(cursor, c);
                                                            cursor += 1;
                                                        }
                                                    }
                                                }
                                            } else if !ctrl
                                                && !ev.keystroke.modifiers.alt
                                            {
                                                if let Some(text) = ch {
                                                    for c in text.chars() {
                                                        if !c.is_control() {
                                                            chars.insert(cursor, c);
                                                            cursor += 1;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    edit.buffer = chars.into_iter().collect();
                                    edit.cursor = cursor;
                                    if moving {
                                        if shift {
                                            if edit.anchor.is_none() {
                                                edit.anchor = Some(before.1);
                                            }
                                        } else {
                                            edit.anchor = None;
                                        }
                                    } else {
                                        edit.anchor = None;
                                    }
                                    if edit.buffer != before.0 {
                                        edit.undo.push(before);
                                        if edit.undo.len() > 200 {
                                            edit.undo.remove(0);
                                        }
                                        edit.redo.clear();
                                    }
                                    cx.notify();
                                },
                            );
                        },
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(accent()))
                                    .child("Editing translation"),
                            )
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_family(UI_FONT)
                                    .text_color(rgb(text_faint()))
                                    .child(source_preview),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_faint()))
                                    .child("Ctrl+Enter save · Esc cancel"),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("edit-area")
                            .w_full()
                            .min_h(px(72.))
                            .max_h(px(150.))
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .overflow_y_scroll()
                            .child(edit_content),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .id("edit-cancel")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.editing = None;
                                            cx.notify();
                                        },
                                    ))
                                    .child("Cancel"),
                            )
                            .child(
                                gpui::div()
                                    .id("edit-save")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .bg(rgb(cta()))
                                    .text_color(rgb(cta_text()))
                                    .hover(|s| s.bg(rgb(cta_hover())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.commit_edit(cx);
                                            cx.notify();
                                        },
                                    ))
                                    .child("Save"),
                            ),
                    );

                if let Some(h) = &self.edit_focus {
                    let h = h.clone();
                    panel = panel
                        .track_focus(&h)
                        .on_mouse_down(gpui::MouseButton::Left, move |_ev, w, _cx| {
                            h.focus(w);
                        });
                }
                right = right.child(panel);
            }

            right = right.child(table_div);
            body = body.child(right);
            content = content.child(body);
            }
        }

        root = root.child(content);

        // ─── status bar: always shows the last log message ───
        let mut statusbar = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_1()
            .w_full()
            .child(
                gpui::div()
                    .w_2()
                    .h_2()
                    .rounded_full()
                    .bg(if self.loading { rgb(yellow()) } else { rgb(green()) }),
            )
            .child(
                gpui::div()
                    .flex_1()
                    .text_sm()
                    .cjk_font_for(&self.log_line)
                    .text_color(rgb(text_secondary()))
                    .child(self.log_line.clone()),
            );
        if self.loading {
            statusbar = statusbar.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("working…"),
            );
        }
        root = root.child(statusbar);

        // ─── bottom-right badges ───
        let mut footer = gpui::div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .justify_end();

        footer = footer.child(
            gpui::div()
                .id("ollama-badge")
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_full()
                .hover(|s| s.bg(rgb(surface_alt())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.check_ollama_once(cx);
                        cx.notify();
                    },
                ))
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Ollama"),
                )
                .child(gpui::div().w_2().h_2().rounded_full().bg(match self.ollama_ok {
                    Some(true) => rgb(green()),
                    Some(false) => rgb(red()),
                    None => rgb(text_faint()),
                })),
        );

        footer = footer.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_full()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("Powered by Rust & GPUI"),
                ),
        );

        root = root.child(footer);

        // ─── context menu ───
        if let Some(menu) = self.menu.clone() {
            let win_w: f32 = w.bounds().size.width.into();
            let win_h: f32 = w.bounds().size.height.into();
            let total_w = 240.0
                + if menu.submenu_open { 304.0 + 4.0 } else { 0.0 };
            let menu_x = menu.x.min(win_w - total_w - 8.0).max(0.0);
            let menu_y = menu.y.min(win_h - 240.0).max(0.0);

            // One container holds the menu and its submenu so every click in
            // either panel is "inside" and cannot fall through to the rows.
            let mut container = gpui::div()
                .id("menu-container")
                .occlude()
                .absolute()
                .left(px(menu_x))
                .top(px(menu_y))
                .flex()
                .items_start()
                .gap_1()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                )
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                )
                .on_mouse_down_out(cx.listener(
                    |state: &mut Self, _ev: &gpui::MouseDownEvent, _w, cx| {
                        state.menu = None;
                        cx.notify();
                    },
                ));

            let mut panel = gpui::div()
                .id("context-menu")
                .w(px(240.))
                .flex()
                .flex_col()
                .py_1()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_md();

            match menu.target.clone() {
                MenuTarget::String(idx) => {
                    let has_translation = self
                        .table
                        .as_ref()
                        .and_then(|t| t.strings.get(idx))
                        .and_then(|s| s.translation.as_deref())
                        .map(|s| !s.is_empty())
                        .unwrap_or(false);

                    let hover_weak = cx.entity().downgrade();
                    panel = panel.child(with_submenu_hover(
                        menu_item(
                            ("menu", 0),
                            "⚡ Translate this string ▸",
                            true,
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    if let Some(menu) = state.menu.as_mut() {
                                        menu.submenu_open = true;
                                    }
                                    cx.notify();
                                },
                            ),
                        ),
                        hover_weak,
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 6),
                        "♻ Re-translate this string",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.translate_indices_with(
                                    vec![idx],
                                    "1 string (re-translate)".into(),
                                    None,
                                    cx,
                                );
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 1),
                        "✎ Edit translation",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  w: &mut gpui::Window,
                                  cx| {
                                state.menu = None;
                                let current = state
                                    .table
                                    .as_ref()
                                    .and_then(|t| t.strings.get(idx))
                                    .and_then(|s| s.translation.clone())
                                    .unwrap_or_default();
                                let cursor = current.chars().count();
                                state.editing =
                                    Some(EditState::new(idx, current, cursor));
                                let h = state
                                    .edit_focus
                                    .get_or_insert_with(|| cx.focus_handle())
                                    .clone();
                                h.focus(w);
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 2),
                        "＝ Set translation to source",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.set_translation_to_source(idx, cx);
                                cx.notify();
                            },
                        ),
                    ));
                    // Copy source to the clipboard.
                    let copy_weak = cx.entity().downgrade();
                    panel = panel.child(menu_item(
                        ("menu", 3),
                        "⧉ Copy source",
                        true,
                        move |_ev: &gpui::ClickEvent,
                              _w: &mut gpui::Window,
                              cx: &mut App| {
                            let src = copy_weak
                                .update(cx, |state: &mut Self, _cx| {
                                    state.menu = None;
                                    state
                                        .table
                                        .as_ref()
                                        .and_then(|t| t.strings.get(idx))
                                        .map(|s| s.source.clone())
                                        .unwrap_or_default()
                                })
                                .unwrap_or_default();
                            if !src.is_empty() {
                                cx.write_to_clipboard(
                                    gpui::ClipboardItem::new_string(src),
                                );
                            }
                        },
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 5),
                        "📖 Add translation to glossary",
                        has_translation,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.add_to_glossary(idx);
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 4),
                        "🗑 Discard translation",
                        has_translation,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.discard_translation(idx, cx);
                                cx.notify();
                            },
                        ),
                    ));
                }
                MenuTarget::StringRange(a, b) => {
                    let n = b.saturating_sub(a) + 1;
                    let hover_weak = cx.entity().downgrade();
                    panel = panel.child(with_submenu_hover(
                        menu_item(
                            ("menu", 0),
                            &format!("⚡ Translate {n} strings ▸"),
                            true,
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    if let Some(menu) = state.menu.as_mut() {
                                        menu.submenu_open = true;
                                    }
                                    cx.notify();
                                },
                            ),
                        ),
                        hover_weak,
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 2),
                        &format!("♻ Re-translate {n} strings"),
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.translate_indices_with(
                                    (a..=b).collect(),
                                    format!("{n} strings (re-translate)"),
                                    None,
                                    cx,
                                );
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 1),
                        &format!("🗑 Discard translations ({n})"),
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.discard_range(a, b, cx);
                                cx.notify();
                            },
                        ),
                    ));
                }
                MenuTarget::File(file) => {
                    let file = file.clone();
                    let (done, total) = self
                        .groups
                        .get(&file)
                        .map(|v| {
                            let done = self
                                .table
                                .as_ref()
                                .map(|t| {
                                    v.iter()
                                        .filter(|&&i| {
                                            !t.strings[i]
                                                .translation
                                                .as_deref()
                                                .unwrap_or("")
                                                .is_empty()
                                        })
                                        .count()
                                })
                                .unwrap_or(0);
                            (done, v.len())
                        })
                        .unwrap_or((0, 0));

                    panel = panel.child(menu_item(
                        ("menu", 0),
                        "⚡ Translate file",
                        done < total,
                        {
                            let file = file.clone();
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.menu = None;
                                    state.selected_file = Some(file.clone());
                                    state.translate_section(cx);
                                    cx.notify();
                                },
                            )
                        },
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 6),
                        "♻ Retranslate whole file",
                        total > 0,
                        {
                            let file = file.clone();
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.menu = None;
                                    state.selected_file = Some(file.clone());
                                    state.retranslate_file(cx);
                                    cx.notify();
                                },
                            )
                        },
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 2),
                        "🗑 Discard translations in file",
                        done > 0,
                        {
                            let file = file.clone();
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.menu = None;
                                    state.discard_file_translations(&file);
                                    cx.notify();
                                },
                            )
                        },
                    ));
                }
                MenuTarget::TranslateButton => {
                    panel = panel.child(menu_item(
                        ("menu", 2),
                        "⤓ Translate whole project",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.translate_project(cx);
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 0),
                        "⚡ Translate untranslated",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.translate_section(cx);
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 1),
                        "♻ Retranslate whole file",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.retranslate_file(cx);
                                cx.notify();
                            },
                        ),
                    ));
                }
                MenuTarget::ImageArea {
                    rel,
                    include,
                    index,
                } => {
                    let rel_rename = rel.clone();
                    panel = panel.child(menu_item(
                        ("menu", 0),
                        "✎ Rename area",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  w: &mut gpui::Window,
                                  cx| {
                                state.menu = None;
                                state.open_area_rename(
                                    rel_rename.clone(),
                                    include,
                                    index,
                                    w,
                                    cx,
                                );
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 1),
                        "🗑 Delete area",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.remove_image_mask(&rel, include, index, cx);
                                cx.notify();
                            },
                        ),
                    ));
                }
                MenuTarget::Project(i) => {
                    panel = panel.child(menu_item(
                        ("menu", 0),
                        "📂 Open project",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                if let Some(e) = state.projects.get(i) {
                                    let p = e.path.clone();
                                    state.open_path(PathBuf::from(p), cx);
                                }
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_divider());
                    panel = panel.child(menu_item(
                        ("menu", 1),
                        "🗑 Remove from dashboard",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.remove_project(i, false);
                                cx.notify();
                            },
                        ),
                    ));
                    panel = panel.child(menu_item(
                        ("menu", 2),
                        "Delete project data",
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.menu = None;
                                state.remove_project(i, true);
                                cx.notify();
                            },
                        ),
                    ));
                }
            }

            let mut submenu_panel: Option<gpui::Stateful<gpui::Div>> = None;
            if menu.submenu_open {
                let indices: Option<Vec<usize>> = match &menu.target {
                    MenuTarget::String(idx) => Some(vec![*idx]),
                    MenuTarget::StringRange(a, b) => Some((*a..=*b).collect()),
                    _ => None,
                };
                if let Some(indices) = indices {
                    let indices = std::sync::Arc::new(indices);
                    let mut sub = gpui::div()
                        .id("model-submenu")
                        .w(px(304.))
                        .flex()
                        .flex_col()
                        .py_1()
                        .bg(rgb(surface()))
                        .border_1()
                        .border_color(rgb(border()))
                        .rounded_md()
                        .child(
                            gpui::div()
                                .px_3()
                                .py_1()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("TRANSLATE WITH MODEL"),
                        );

                    let default_label =
                        format!("Default · {}", self.settings.model);
                    {
                        let inds = indices.clone();
                        sub = sub.child(menu_item(
                            ("submenu", 0),
                            &default_label,
                            true,
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    let n = inds.len();
                                    state.menu = None;
                                    state.translate_indices(
                                        inds.as_ref().clone(),
                                        format!("{n} strings"),
                                        cx,
                                    );
                                    cx.notify();
                                },
                            ),
                        ));
                    }
                    for (mi, model) in self.models.iter().enumerate() {
                        let inds = indices.clone();
                        let model = model.clone();
                        let label = model.clone();
                        sub = sub.child(menu_item(
                            ("submenu", mi + 1),
                            &label,
                            true,
                            cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    let n = inds.len();
                                    state.menu = None;
                                    state.translate_indices_with(
                                        inds.as_ref().clone(),
                                        format!("{n} strings via {model}"),
                                        Some(model.clone()),
                                        cx,
                                    );
                                    cx.notify();
                                },
                            ),
                        ));
                    }
                    if self.models.is_empty() {
                        sub = sub.child(
                            gpui::div()
                                .px_3()
                                .py_2()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("No models loaded"),
                        );
                    }
                    submenu_panel = Some(sub);
                }
            }

            container = container.child(panel);
            if let Some(sub) = submenu_panel {
                container = container.child(sub);
            }
            root = root.child(container);
        }

        // ─── toast ───
        if let Some(t) = self.toast.clone() {
            let color = match t.kind {
                ToastKind::Error => rgb(red()),
                ToastKind::Info => rgb(accent()),
            };
            let toast_win_w: f32 = w.bounds().size.width.into();
            let toast_w = (toast_win_w - 120.0).clamp(280.0, 760.0);
            root = root.child(
                gpui::div()
                    .absolute()
                    .top(px(54.))
                    .left(px((toast_win_w - toast_w) / 2.0))
                    .w(px(toast_w))
                    .flex()
                    .child(
                        gpui::div()
                            .id("toast")
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .px_4()
                            .py_2()
                            .bg(rgb(surface()))
                            .border_1()
                            .border_color(color)
                            .rounded_md()
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.toast = None;
                                    cx.notify();
                                },
                            ))
                            .child(gpui::div().w_1().h_4().bg(color).rounded_sm())
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(t.message.clone()),
                            ),
                    ),
            );
        }

        // ─── scrollbar drag catcher ───
        // While dragging, a full-window layer receives every mouse move so the
        // thumb follows the pointer even outside the 10px scrollbar strip.
        if self.scroll_drag.is_some() {
            let move_weak = cx.entity().downgrade();
            let up_weak = cx.entity().downgrade();
            let up_out_weak = cx.entity().downgrade();
            root = root.child(
                gpui::div()
                    .id("scroll-drag-layer")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                    )
                    .on_mouse_move(
                        move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                            let Some(entity) = move_weak.upgrade() else {
                                return;
                            };
                            let y: f32 = ev.position.y.into();
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    let Some(d) = state.scroll_drag else {
                                        return;
                                    };
                                    let pos = (d.start_pos
                                        + (y - d.start_y) * (d.max / d.travel.max(1.0)))
                                    .clamp(0.0, d.max);
                                    let handle = match d.target {
                                        ScrollTarget::Table => state.table_scroll.clone(),
                                        ScrollTarget::Files => state.files_scroll.clone(),
                                        ScrollTarget::Images => state.image_scroll.clone(),
                                    };
                                    handle.0.borrow().base_handle.set_offset(
                                        gpui::Point::new(px(0.), px(-pos)),
                                    );
                                    cx.notify();
                                },
                            );
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            let Some(entity) = up_weak.upgrade() else {
                                return;
                            };
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    state.scroll_drag = None;
                                    cx.notify();
                                },
                            );
                        },
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            let Some(entity) = up_out_weak.upgrade() else {
                                return;
                            };
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    state.scroll_drag = None;
                                    cx.notify();
                                },
                            );
                        },
                    ),
            );
        }

        // ─── image text box redraw drag catcher ───
        if self.image_box_drag.is_some() {
            let move_weak = cx.entity().downgrade();
            let move_bounds = self.image_frame_bounds.clone();
            let up_weak = cx.entity().downgrade();
            let out_weak = cx.entity().downgrade();
            root = root.child(
                gpui::div()
                    .id("image-box-drag-layer")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                    )
                    .on_mouse_move(
                        move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                            let Some(bounds) = move_bounds.get() else {
                                return;
                            };
                            let bw: f32 = bounds.size.width.into();
                            let bh: f32 = bounds.size.height.into();
                            if bw <= 0.0 || bh <= 0.0 {
                                return;
                            }
                            let origin_x: f32 = bounds.origin.x.into();
                            let origin_y: f32 = bounds.origin.y.into();
                            let px_x: f32 = ev.position.x.into();
                            let px_y: f32 = ev.position.y.into();
                            let nx =
                                ((px_x - origin_x) / bw * 1000.0).clamp(0.0, 1000.0);
                            let ny =
                                ((px_y - origin_y) / bh * 1000.0).clamp(0.0, 1000.0);
                            let _ = move_weak.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    if let Some(drag) = state.image_box_drag.as_mut() {
                                        drag.cur_x = nx;
                                        drag.cur_y = ny;
                                        cx.notify();
                                    }
                                },
                            );
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            let Some(entity) = up_weak.upgrade() else {
                                return;
                            };
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    state.finish_image_box_drag(cx);
                                },
                            );
                        },
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            let Some(entity) = out_weak.upgrade() else {
                                return;
                            };
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    state.image_box_drag = None;
                                    cx.notify();
                                },
                            );
                        },
                    ),
            );
        }

        // ─── image pan drag catcher ───
        if self.image_pan_drag.is_some() {
            let move_weak = cx.entity().downgrade();
            let up_weak = cx.entity().downgrade();
            let up_mid_weak = cx.entity().downgrade();
            let out_weak = cx.entity().downgrade();
            let out_mid_weak = cx.entity().downgrade();
            root = root.child(
                gpui::div()
                    .id("image-pan-drag-layer")
                    .occlude()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Middle,
                        |_ev: &gpui::MouseDownEvent, _w, _cx| {},
                    )
                    .on_mouse_move(
                        move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                            let px_x: f32 = ev.position.x.into();
                            let py_y: f32 = ev.position.y.into();
                            let Some(entity) = move_weak.upgrade() else {
                                return;
                            };
                            let _ = entity.update(
                                cx,
                                |state: &mut AppState,
                                 cx: &mut gpui::Context<AppState>| {
                                    if let Some(drag) = state.image_pan_drag {
                                        state.image_pan.0 =
                                            drag.start_pan_x + (px_x - drag.start_x);
                                        state.image_pan.1 =
                                            drag.start_pan_y + (py_y - drag.start_y);
                                        state.clamp_image_pan();
                                        cx.notify();
                                    }
                                },
                            );
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            if let Some(entity) = up_weak.upgrade() {
                                let _ = entity.update(
                                    cx,
                                    |state: &mut AppState,
                                     cx: &mut gpui::Context<AppState>| {
                                        state.image_pan_drag = None;
                                        cx.notify();
                                    },
                                );
                            }
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Middle,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            if let Some(entity) = up_mid_weak.upgrade() {
                                let _ = entity.update(
                                    cx,
                                    |state: &mut AppState,
                                     cx: &mut gpui::Context<AppState>| {
                                        state.image_pan_drag = None;
                                        cx.notify();
                                    },
                                );
                            }
                        },
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            if let Some(entity) = out_weak.upgrade() {
                                let _ = entity.update(
                                    cx,
                                    |state: &mut AppState,
                                     cx: &mut gpui::Context<AppState>| {
                                        state.image_pan_drag = None;
                                        cx.notify();
                                    },
                                );
                            }
                        },
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Middle,
                        move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                            if let Some(entity) = out_mid_weak.upgrade() {
                                let _ = entity.update(
                                    cx,
                                    |state: &mut AppState,
                                     cx: &mut gpui::Context<AppState>| {
                                        state.image_pan_drag = None;
                                        cx.notify();
                                    },
                                );
                            }
                        },
                    ),
            );
        }

        // ─── project dialogs ───
        if let Some((backdrop, panel)) = self.render_new_project_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_project_settings_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_area_rename_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_text_style_modal(w, cx) {
            let mut layer = gpui::div()
                .id("modal-layer")
                .occlude()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w_full()
                .h_full()
                .child(backdrop)
                .child(panel);
            if self.rotation_slider_dragging {
                layer = layer.child(self.render_rotation_drag_layer(cx));
            }
            root = root.child(
                gpui::deferred(layer).with_priority(100),
            );
        }

        if sim {
            eprintln!("[mima] render exit {:?}", self.selected_file);
        }

        root
    }
}

// ─── Main ────────────────────────────────────────────────────────────────

fn main() {
    let args: Vec<String> = std::env::args().collect();

    Application::new().run(move |cx: &mut App| {
        let game_path = args.get(1).cloned();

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

        cx.open_window(opts, |_window, cx| {
            cx.new(move |ctx: &mut gpui::Context<AppState>| {
                let mut state = AppState::new(ctx);
                if let Some(path) = game_path {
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
                state.start_ollama_watch(ctx);
                state.start_scroll_watch(ctx);
                state.start_ui_tick(ctx);
                state
            })
        })
        .expect("failed to open window");
    });
}
