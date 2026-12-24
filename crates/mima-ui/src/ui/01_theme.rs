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

