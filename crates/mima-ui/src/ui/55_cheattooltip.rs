/// Lightweight text tooltip used by Cheats launch options.
struct CheatTooltip {
    text: String,
}

impl gpui::Render for CheatTooltip {
    fn render(
        &mut self,
        _w: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
            .max_w(px(360.))
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(cta()))
            .border_1()
            .border_color(rgb(border()))
            .text_xs()
            .text_color(rgb(cta_text()))
            .child(self.text.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheatEngineFilter {
    All,
    RpgMaker,
    RenPy,
    Kirikiri,
    Other,
}

impl CheatEngineFilter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::RpgMaker,
        Self::RenPy,
        Self::Kirikiri,
        Self::Other,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::RpgMaker => "RPG Maker",
            Self::RenPy => "Ren'Py",
            Self::Kirikiri => "KiriKiri",
            Self::Other => "Other",
        }
    }

    fn matches(self, engine: &str) -> bool {
        let engine = engine.to_lowercase();
        let rpg = engine.contains("rpg maker");
        let renpy = engine.contains("ren'py") || engine.contains("renpy");
        let kirikiri = engine.contains("kirikiri");
        match self {
            Self::All => true,
            Self::RpgMaker => rpg,
            Self::RenPy => renpy,
            Self::Kirikiri => kirikiri,
            Self::Other => !rpg && !renpy && !kirikiri,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheatLaunchPhase {
    Starting,
    Running,
    RunningNoWindow,
}

impl CheatLaunchPhase {
    fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting…",
            Self::Running => "Running",
            Self::RunningNoWindow => "Running (no window detected)",
        }
    }
}

/// Persistent result panel shown after a launch exits before a window appears
/// (or exits non-zero), including the end of the game log.
#[derive(Clone)]
struct CheatLaunchReport {
    game_path: String,
    heading: String,
    detail: String,
    log_tail: Vec<String>,
    is_error: bool,
}

struct CheatGameProcess {
    game_path: String,
    executable: String,
    child: std::process::Child,
    pid: u32,
    log_file: PathBuf,
    started_at: std::time::Instant,
    phase: CheatLaunchPhase,
    window_title: Option<String>,
    closing_at: Option<std::time::Instant>,
    kill_sent: bool,
    kill_targets: Vec<mima_core::launcher::TrackedProcess>,
}

const CHEAT_WINDOW_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

const MAX_CHEAT_GAMES: usize = 50;

const CHEAT_LOCALE_OPTIONS: &[(&str, Option<&str>)] = &[
    ("System default", None),
    ("English (US)", Some("en_US.UTF-8")),
    ("English (UK)", Some("en_GB.UTF-8")),
    ("日本語 (Japanese)", Some("ja_JP.UTF-8")),
    ("简体中文 (Chinese)", Some("zh_CN.UTF-8")),
    ("繁體中文 (Traditional)", Some("zh_TW.UTF-8")),
    ("한국어 (Korean)", Some("ko_KR.UTF-8")),
    ("Español (Spanish)", Some("es_ES.UTF-8")),
    ("Français (French)", Some("fr_FR.UTF-8")),
    ("Deutsch (German)", Some("de_DE.UTF-8")),
    ("Português (Brasil)", Some("pt_BR.UTF-8")),
    ("Русский (Russian)", Some("ru_RU.UTF-8")),
];

fn cheat_locale_label(locale: Option<&str>) -> String {
    for (label, code) in CHEAT_LOCALE_OPTIONS {
        if *code == locale {
            return (*label).to_string();
        }
    }
    locale.unwrap_or("System default").to_string()
}

fn cheat_history_file() -> Option<PathBuf> {
    Some(config_dir()?.join("cheats.json"))
}

fn engine_id_from_label(label: &str) -> EngineId {
    match label.trim() {
        "RPG Maker MV" => EngineId::RpgMakerMv,
        "RPG Maker MZ" => EngineId::RpgMakerMz,
        "Ren'Py" => EngineId::RenPy,
        "KiriKiri" => EngineId::Kirikiri,
        "TyranoScript" => EngineId::TyranoScript,
        "LiveMaker" => EngineId::LiveMaker,
        "Artemis" => EngineId::Artemis,
        _ => EngineId::Unsupported,
    }
}

/// Sidebar search: game name, path, engine, and installable cheat catalog.
fn cheat_game_matches_query(game: &CheatGameEntry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    if game.name.to_lowercase().contains(&query)
        || game.path.to_lowercase().contains(&query)
        || game.engine.to_lowercase().contains(&query)
    {
        return true;
    }
    mima_core::cheats::catalog_matches(engine_id_from_label(&game.engine), &query)
}

fn read_cheat_log_tail(path: &std::path::Path, max_lines: usize) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let start = bytes.len().saturating_sub(16 * 1024);
    let text = String::from_utf8_lossy(&bytes[start..]);
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(max_lines);
    lines[skip..]
        .iter()
        .map(|line| {
            let line = line.trim_end();
            let count = line.chars().count();
            if count > 240 {
                format!("{}…", line.chars().take(240).collect::<String>())
            } else {
                line.to_string()
            }
        })
        .collect()
}

fn open_external_path(path: &std::path::Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("not found: {}", path.display()));
    }
    std::process::Command::new("xdg-open")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open {}: {e}", path.display()))
}

fn default_launch_log_file() -> PathBuf {
    if let Some(value) = std::env::var_os("LOG_FILE") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Games/Prefix/latest.log")
}

fn load_cheat_games() -> Vec<CheatGameEntry> {
    let Some(file) = cheat_history_file() else {
        return Vec::new();
    };
    let mut games: Vec<CheatGameEntry> = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    games.retain(|g| !g.path.trim().is_empty());
    games.truncate(MAX_CHEAT_GAMES);
    games
}

fn save_cheat_games(games: &[CheatGameEntry]) {
    let Some(file) = cheat_history_file() else {
        return;
    };
    if let Ok(json) = serde_json::to_string_pretty(games) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

/// Display name for a game folder, using the parent when the picked folder is
/// `www` or `Game`.
fn cheat_game_name(root: &std::path::Path) -> String {
    let file = root.file_name().map(|n| n.to_string_lossy().into_owned());
    if matches!(file.as_deref(), Some("www") | Some("Game")) {
        if let Some(parent) = root.parent().and_then(|p| p.file_name()) {
            return parent.to_string_lossy().into_owned();
        }
    }
    file.unwrap_or_else(|| "Game".into())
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

