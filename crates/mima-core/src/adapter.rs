//! Engine adapters: detect a game's engine and (later) extract/apply.

use std::path::Path;

/// Engines Mima understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineId {
    RpgMakerMv,
    RpgMakerMz,
    Kirikiri,
    RenPy,
    TyranoScript,
    LiveMaker,
    Artemis,
    Unsupported,
}

impl EngineId {
    pub fn label(&self) -> &'static str {
        match self {
            EngineId::RpgMakerMv => "RPG Maker MV",
            EngineId::RpgMakerMz => "RPG Maker MZ",
            EngineId::Kirikiri => "KiriKiri",
            EngineId::RenPy => "Ren'Py",
            EngineId::TyranoScript => "TyranoScript",
            EngineId::LiveMaker => "LiveMaker",
            EngineId::Artemis => "Artemis",
            EngineId::Unsupported => "Unsupported",
        }
    }
}

/// Detect the engine of a game folder.
///
/// Mirrors the heuristic we reverse-engineered from XLibrary:
/// find `data/System.json`, then check which core script sits beside it.
pub fn detect_engine(root: &Path) -> EngineId {
    // RPG Maker desktop builds: data/ at root (MZ) or under www/ (MV).
    for base in ["", "www/"] {
        let data = root.join(format!("{base}data"));
        if data.join("System.json").is_file() {
            let js = root.join(format!("{base}js"));
            if js.join("rmmz_core.js").is_file() {
                return EngineId::RpgMakerMz;
            }
            if js.join("rpg_core.js").is_file() {
                return EngineId::RpgMakerMv;
            }
        }
    }
    // KiriKiri games ship scripts in XP3 archives (usually data.xp3 plus
    // scenario archives) at the game root.
    if let Ok(entries) = std::fs::read_dir(root) {
        let has_xp3 = entries.flatten().any(|entry| {
            let path = entry.path();
            path.is_file()
                && path
                    .extension()
                    .map(|x| x.eq_ignore_ascii_case("xp3"))
                    .unwrap_or(false)
        });
        if has_xp3 {
            return EngineId::Kirikiri;
        }
    }
    // TyranoScript games ship data/scenario/*.ks, usually inside an Electron
    // app.asar (resources/app.asar), or as a loose/web project folder.
    if let Some(archive) = crate::tyrano::find_tyrano_asar(root) {
        if crate::tyrano::is_tyrano_asar_path(&archive) {
            return EngineId::TyranoScript;
        }
    }
    if crate::tyrano::find_tyrano_loose(root).is_some() {
        return EngineId::TyranoScript;
    }
    // LiveMaker 3 games store compiled .lsb scripts in a VFF archive
    // (usually game.dat plus 1 GiB continuation parts).
    if crate::livemaker::detect(root) {
        return EngineId::LiveMaker;
    }
    // Artemis Engine games store resources in PF8 `.pfs` archives (possibly
    // split into `.pfs.000`, `.pfs.001`, ... continuation files).
    if crate::artemis::detect(root) {
        return EngineId::Artemis;
    }
    // Ren'Py games: `game/` holds loose .rpy/.rpyc scripts or .rpa archives,
    // and the Ren'Py runtime or a script_version marker sits beside it.
    let renpy_game = root.join("game");
    if renpy_game.is_dir() {
        fn has_script_ext(dir: &std::path::Path, depth: u8) -> bool {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return false;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if path.is_dir() {
                    if depth == 0 || name == "cache" || name == "saves" || name == "tl" {
                        continue;
                    }
                    if has_script_ext(&path, depth - 1) {
                        return true;
                    }
                } else if [".rpa", ".rpy", ".rpyc", ".rpym", ".rpymc"]
                    .iter()
                    .any(|ext| name.ends_with(ext))
                {
                    return true;
                }
            }
            false
        }
        if has_script_ext(&renpy_game, 3) {
            let has_runtime = root.join("renpy").is_dir() || root.join("lib").is_dir();
            if has_runtime || renpy_game.join("script_version.txt").is_file() {
                return EngineId::RenPy;
            }
        }
    }
    EngineId::Unsupported
}
