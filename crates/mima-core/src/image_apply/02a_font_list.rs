/// List usable font filenames shipped in the game's `fonts/` folder.
/// If the game ships no fonts (common for KiriKiri, which uses system fonts),
/// fall back to installed CJK font families from fontconfig.
pub fn list_game_fonts(root: &Path) -> Vec<String> {
    let dir = root.join("fonts");
    let mut names: Vec<String> = Vec::new();
    let is_font_file = |name: &str| {
        let lower = name.to_lowercase();
        [".ttf", ".otf", ".ttc", ".woff"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    };
    if let Ok(entries) = std::fs::read_dir(&dir) {
        names = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|name| is_font_file(name))
            .collect();
    }
    // Ren'Py can ship fonts inside game/ or its .rpa archive.
    let game_fonts = root.join("game").join("fonts");
    if let Ok(entries) = std::fs::read_dir(&game_fonts) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if is_font_file(name) {
                    names.push(format!("game/fonts/{name}"));
                }
            }
        }
    }
    names.extend(crate::renpy::list_rpa_fonts(root));
    // Artemis games ship fonts inside PF8 archives (e.g. font/...otf).
    names.extend(crate::artemis::scan_pf8_font_entries(root));
    names.sort_by_key(|name| {
        let lower = name.to_lowercase();
        let bold_rank = if lower.contains("bold") { 0 } else { 1 };
        (bold_rank, lower)
    });
    names.dedup();
    if names.is_empty() {
        names = list_system_cjk_families();
    }
    names
}

fn list_system_cjk_families() -> Vec<String> {
    let Ok(output) = Command::new("fc-list")
        .args(["-f", "%{family}\n", ":lang=ja"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut names: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let Some(name) = line
            .split(',')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower == "fixed" || lower.starts_with("unifont") {
            continue;
        }
        names.push(name.to_string());
    }
    names.sort_by_key(|name| system_family_rank(name));
    names.dedup();
    names
}

fn system_family_rank(name: &str) -> (u8, String) {
    let lower = name.to_ascii_lowercase();
    let rank = if lower == "noto sans cjk jp" {
        0
    } else if lower == "noto serif cjk jp" {
        1
    } else if lower.contains("sans") && lower.contains("cjk jp") && !lower.contains("mono") {
        2
    } else if lower.contains("serif") && lower.contains("cjk jp") {
        3
    } else if lower.contains("sans") && lower.contains("cjk sc") && !lower.contains("mono") {
        4
    } else if lower.contains("serif") && lower.contains("cjk sc") {
        5
    } else {
        6
    };
    (rank, lower)
}

