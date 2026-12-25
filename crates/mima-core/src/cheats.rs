//! Engine-specific installable cheats for the Cheats tab.
//!
//! RPG Maker MV/MZ cheats install one `MimaCheats.js` plugin (registered in
//! `js/plugins.js`) whose flags select the enabled features. The bundled
//! paramonos RPG Maker MV/MZ Cheat UI is installed separately as
//! `<www>/cheat/` plus a `js/main.js` loader hook. Ren'Py cheats
//! install a small `game/mima_cheats.rpy` init file. Installed state and
//! original-file backups live under `<game>/.mima/cheats/` so uninstalling
//! restores the game files.

use crate::adapter::EngineId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

include!("cheats/01_cheatinfo.rs");
include!("cheats/02_rel_prefix.rs");
include!("cheats/03_apply_rpgm.rs");
include!("cheats/04_is_generic_game_token.rs");
include!("cheats/05_find_game_save_file_in_prefix.rs");
include!("cheats/06_tyrano_cheats.rs");
include!("cheats/07_apply_tyrano.rs");

#[cfg(test)]
mod tests {
    include!("cheats/tests/01_tests.rs");
    include!("cheats/tests/02_finds_unity_save_inside_wine_prefix.rs");
    include!("cheats/tests/03_tyrano_cheats.rs");
}
