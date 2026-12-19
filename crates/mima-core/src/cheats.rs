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
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheatInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub note: &'static str,
    pub installed: bool,
}

struct CheatDef {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    note: &'static str,
}

const RPGM_CHEATS: &[CheatDef] = &[
    CheatDef {
        id: "rpgm_cheat_ui",
        title: "RPG Maker Cheat UI (C)",
        description: "Installs the bundled paramonos RPG Maker MV/MZ Cheat UI v2.3.0 window: edit items, skills, stats, switches and variables, teleport on a map minimap, control battles, change game speed, view message logs and more.",
        note: "Press C in-game to open the cheat window (Esc closes); Ctrl+K searches features, M opens the minimap, H opens the message log. Bundled in Mima; restart the game after installing or uninstalling.",
    },
    CheatDef {
        id: "rpgm_cheat_menu",
        title: "In-game Cheat Menu",
        description: "Adds an F8 overlay with buttons for +100,000 gold, max gold (999,999,999), \
                      heal party, party level +5, all items x99, and a walk-through-walls toggle.",
        note: "Press F8 in-game to open or close the cheat menu.",
    },
    CheatDef {
        id: "rpgm_walk_through",
        title: "Walk Through Walls",
        description: "Keeps the player able to walk through walls, objects, and map boundaries \
                      while exploring.",
        note: "Applies immediately after restarting the game.",
    },
    CheatDef {
        id: "rpgm_no_encounters",
        title: "No Random Encounters",
        description: "Disables random map encounters, so you only fight scripted battles.",
        note: "Applies immediately after restarting the game.",
    },
    CheatDef {
        id: "rpgm_max_gold_start",
        title: "Start With Max Gold",
        description: "Sets party gold to 999,999,999 whenever a new game is started.",
        note: "Only applies to newly started games; use the cheat menu to change an existing save.",
    },
];

const RENPY_CHEATS: &[CheatDef] = &[
    CheatDef {
        id: "renpy_console",
        title: "Developer Console & Dev Menu",
        description: "Enables Ren'Py's Python console (press ` or the console key) and the \
                      developer menu (Shift+D) for direct variable edits and scene navigation.",
        note: "Restart the game, then press ` for the console. Use `store.variable` names to edit values.",
    },
    CheatDef {
        id: "renpy_skip_unseen",
        title: "Skip Unseen Text",
        description: "Turns on skip-unseen and skip-after-choices, with skipping allowed even on \
                      text you have not read yet.",
        note: "Use the game's Skip control (usually Tab or Ctrl) to fast-forward.",
    },
    CheatDef {
        id: "renpy_unlimited_rollback",
        title: "Unlimited Rollback",
        description: "Raises the rollback history and hard rollback limits so you can step back \
                      much farther through dialogue and choices.",
        note: "Use the mouse wheel or Page Up to roll back during dialogue.",
    },
    CheatDef {
        id: "renpy_urm_mod",
        title: "0x52 URM Cheat Mod",
        description: "Installs the bundled 0x52 URM (Universal Ren'Py Mod) cheat menu archive as \
                      game/0x52_URM.rpa. Adds an in-game cheat/mod menu without needing the \
                      original download folder.",
        note: "Bundled inside Mima. Restart the game after installing or uninstalling.",
    },
];

/// Bundled 0x52 URM cheat mod archive. It is embedded in the Mima binary so
/// installing the Ren'Py cheat never depends on the original Downloads path.
const RENPY_URM_RPA: &[u8] = include_bytes!("../assets/cheats/0x52_URM.rpa");
const RENPY_URM_REL: &str = "game/0x52_URM.rpa";

const RPGM_JS: &str = r#"// MimaCheats.js — installed by Mima's Cheats tab.
(function () {
  "use strict";
  var params = PluginManager.parameters("MimaCheats");
  function enabled(name) {
    return String(params[name] || "").toLowerCase() === "true";
  }
  var cheatMenu = enabled("cheatMenu");
  var walkThrough = enabled("walkThrough");
  var noEncounters = enabled("noEncounters");
  var maxGoldStart = enabled("maxGoldStart");

  if (noEncounters) {
    if (typeof Game_Map !== "undefined" && Game_Map.prototype.updateEncounter) {
      Game_Map.prototype.updateEncounter = function () {};
    }
    if (typeof Game_Player !== "undefined" && Game_Player.prototype.updateEncounter) {
      Game_Player.prototype.updateEncounter = function () {};
    }
  }

  if (walkThrough) {
    if (typeof Game_Player !== "undefined" && Game_Player.prototype.update) {
      var _mimaPlayerUpdate = Game_Player.prototype.update;
      Game_Player.prototype.update = function (sceneActive) {
        _mimaPlayerUpdate.call(this, sceneActive);
        this._through = true;
      };
    }
  }

  if (maxGoldStart) {
    if (typeof DataManager !== "undefined" && DataManager.setupNewGame) {
      var _mimaSetupNewGame = DataManager.setupNewGame;
      DataManager.setupNewGame = function () {
        _mimaSetupNewGame.call(this);
        if (typeof $gameParty !== "undefined" && $gameParty) {
          $gameParty._gold = 999999999;
        }
      };
    }
  }

  if (cheatMenu && !window.MimaCheatsMenuInstalled) {
    window.MimaCheatsMenuInstalled = true;
    window.addEventListener("keydown", function (event) {
      if (event.key !== "F8") {
        return;
      }
      event.preventDefault();
      var existing = document.getElementById("mima-cheats-overlay");
      if (existing && existing.parentNode) {
        existing.parentNode.removeChild(existing);
        return;
      }
      var overlay = document.createElement("div");
      overlay.id = "mima-cheats-overlay";
      overlay.style.cssText = "position:fixed;right:16px;top:16px;z-index:999999;background:#1e1e2e;color:#fff;padding:12px;border-radius:8px;font:14px sans-serif;min-width:215px;box-shadow:0 4px 16px rgba(0,0,0,.5)";
      var title = document.createElement("div");
      title.textContent = "Mima Cheats (F8 to close)";
      title.style.cssText = "font-weight:bold;margin-bottom:8px";
      overlay.appendChild(title);
      function addButton(label, fn) {
        var b = document.createElement("button");
        b.type = "button";
        b.textContent = label;
        b.style.cssText = "display:block;width:100%;margin:4px 0;padding:6px 8px;border:0;border-radius:4px;background:#45475a;color:#fff;cursor:pointer;text-align:left";
        b.onclick = function () {
          try {
            fn();
          } catch (e) {
            console.error(e);
            alert("Cheat failed: " + e);
          }
        };
        overlay.appendChild(b);
      }
      addButton("Gold +100,000", function () {
        $gameParty.gainGold(100000);
      });
      addButton("Max Gold (999,999,999)", function () {
        $gameParty._gold = 999999999;
      });
      addButton("Heal Party", function () {
        $gameParty.members().forEach(function (actor) {
          actor._hp = actor.mhp;
          actor._mp = actor.mmp;
          if (actor.refresh) {
            actor.refresh();
          }
        });
      });
      addButton("Party Level +5", function () {
        $gameParty.members().forEach(function (actor) {
          for (var i = 0; i < 5; i++) {
            if (!actor.isMaxLevel || !actor.isMaxLevel()) {
              try {
                actor.changeExp(actor.nextLevelExp(), false);
              } catch (e) {
                console.error(e);
                break;
              }
            }
          }
        });
      });
      addButton("All Items x99", function () {
        var lists = [$dataItems, $dataWeapons, $dataArmors];
        for (var li = 0; li < lists.length; li++) {
          var list = lists[li];
          if (!list) {
            continue;
          }
          for (var i = 1; i < list.length; i++) {
            if (list[i] && list[i].name) {
              $gameParty.gainItem(list[i], 99);
            }
          }
        }
      });
      addButton("Toggle Walk Through Walls", function () {
        if (typeof $gamePlayer !== "undefined" && $gamePlayer) {
          $gamePlayer._through = !$gamePlayer._through;
        }
      });
      document.body.appendChild(overlay);
    });
  }
})();
"#;

const RPGM_PLUGIN_NAME: &str = "MimaCheats";
const RPGM_PLUGIN_DESC: &str = "Mima Cheats";

/// Bundled paramonos RPG Maker MV/MZ Cheat UI v2.3.0. Embedded in Mima so
/// installing it never depends on the original Downloads folder or network.
const RPGM_CHEAT_UI_FILES: &[(&str, &[u8])] = &[
    (
        "cheat.css",
        include_bytes!("../assets/cheats/rpgm-cheat-ui/cheat/cheat.css"),
    ),
    (
        "cheat.js",
        include_bytes!("../assets/cheats/rpgm-cheat-ui/cheat/cheat.js"),
    ),
    (
        "init/import.js",
        include_bytes!("../assets/cheats/rpgm-cheat-ui/cheat/init/import.js"),
    ),
    (
        "LICENSES.txt",
        include_bytes!("../assets/cheats/rpgm-cheat-ui/cheat/LICENSES.txt"),
    ),
];
const RPGM_CHEAT_UI_VERSION_JSON: &[u8] =
    include_bytes!("../assets/cheats/rpgm-cheat-ui/cheat-version-description.json");

fn catalog(engine: EngineId) -> &'static [CheatDef] {
    match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => RPGM_CHEATS,
        EngineId::RenPy => RENPY_CHEATS,
        _ => &[],
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Manifest {
    #[serde(default)]
    installed: Vec<String>,
}

fn manifest_file(root: &Path) -> PathBuf {
    root.join(".mima").join("cheats").join("manifest.json")
}

fn backup_dir(root: &Path) -> PathBuf {
    root.join(".mima").join("cheats").join("backup")
}

fn load_manifest(root: &Path) -> Manifest {
    std::fs::read_to_string(manifest_file(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_manifest(root: &Path, manifest: &Manifest) -> Result<(), String> {
    let path = manifest_file(root);
    if manifest.installed.is_empty() {
        if path.is_file() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove cheat manifest: {e}"))?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create cheat state folder: {e}"))?;
    }
    let text = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    std::fs::write(&path, text)
        .map_err(|e| format!("cannot write cheat manifest {}: {e}", path.display()))
}

fn backup_if_missing(root: &Path, rel: &str) -> Result<(), String> {
    let src = root.join(rel);
    if !src.is_file() {
        return Ok(());
    }
    let dst = backup_dir(root).join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
    }
    std::fs::copy(&src, &dst)
        .map_err(|e| format!("cannot back up {}: {e}", src.display()))?;
    Ok(())
}

fn restore_or_remove(root: &Path, rel: &str) -> Result<(), String> {
    let target = root.join(rel);
    let backup = backup_dir(root).join(rel);
    if backup.is_file() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create game folder: {e}"))?;
        }
        std::fs::copy(&backup, &target)
            .map_err(|e| format!("cannot restore {}: {e}", target.display()))?;
    } else if target.is_file() {
        std::fs::remove_file(&target)
            .map_err(|e| format!("cannot remove {}: {e}", target.display()))?;
    }
    Ok(())
}

fn rpgm_base(root: &Path, engine: EngineId) -> Option<PathBuf> {
    match engine {
        EngineId::RpgMakerMv => {
            for base in [root.join("www"), root.to_path_buf()] {
                if base.join("js").join("rpg_core.js").is_file()
                    || base.join("data").join("System.json").is_file()
                {
                    return Some(base);
                }
            }
            None
        }
        EngineId::RpgMakerMz => {
            for base in [root.to_path_buf(), root.join("www")] {
                if base.join("js").join("rmmz_core.js").is_file()
                    || base.join("data").join("System.json").is_file()
                {
                    return Some(base);
                }
            }
            None
        }
        _ => None,
    }
}

fn rel_prefix(root: &Path, base: &Path) -> String {
    let rel = base.strip_prefix(root).unwrap_or(Path::new(""));
    if rel.as_os_str().is_empty() {
        String::new()
    } else {
        format!("{}/", rel.to_string_lossy().replace('\\', "/"))
    }
}

/// Return the first matching `[` ... `]` span around the `$plugins` array.
fn find_plugin_array_span(text: &str) -> Result<(usize, usize), String> {
    let var_pos = text
        .find("$plugins")
        .ok_or_else(|| "plugins.js has no $plugins array".to_string())?;
    let start = text[var_pos..]
        .find('[')
        .map(|i| var_pos + i)
        .ok_or_else(|| "plugins.js has no $plugins array".to_string())?;
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, &b) in bytes[start..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((start, start + offset));
                }
            }
            _ => {}
        }
    }
    Err("plugins.js has an unterminated $plugins array".into())
}

fn parse_plugins(text: &str) -> Result<(Vec<Value>, usize, usize), String> {
    let (start, end) = find_plugin_array_span(text)?;
    let value: Value = serde_json::from_str(&text[start..=end])
        .map_err(|e| format!("cannot parse plugins.js $plugins array: {e}"))?;
    let items = value
        .as_array()
        .cloned()
        .ok_or_else(|| "plugins.js $plugins is not an array".to_string())?;
    Ok((items, start, end))
}

fn render_plugins_js(text: &str, items: &[Value], start: usize, end: usize) -> String {
    let body: Vec<String> = items
        .iter()
        .map(|item| serde_json::to_string(item).unwrap_or_default())
        .collect();
    let mut out = String::with_capacity(text.len() + 256);
    out.push_str(&text[..start]);
    out.push_str("[\n");
    out.push_str(&body.join(",\n"));
    if !body.is_empty() {
        out.push('\n');
    }
    out.push(']');
    out.push_str(&text[end + 1..]);
    out
}

fn rpgm_params(installed: &[String]) -> [(&'static str, bool); 4] {
    [
        (
            "cheatMenu",
            installed.iter().any(|id| id == "rpgm_cheat_menu"),
        ),
        (
            "walkThrough",
            installed.iter().any(|id| id == "rpgm_walk_through"),
        ),
        (
            "noEncounters",
            installed.iter().any(|id| id == "rpgm_no_encounters"),
        ),
        (
            "maxGoldStart",
            installed.iter().any(|id| id == "rpgm_max_gold_start"),
        ),
    ]
}

fn remove_path(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            std::fs::remove_dir_all(path)
                .map_err(|e| format!("cannot remove folder {}: {e}", path.display()))
        }
        Ok(_) => std::fs::remove_file(path)
            .map_err(|e| format!("cannot remove file {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot inspect {}: {e}", path.display())),
    }
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst)
        .map_err(|e| format!("cannot create folder {}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src)
        .map_err(|e| format!("cannot read folder {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read folder {}: {e}", src.display()))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let ft = entry
            .file_type()
            .map_err(|e| format!("cannot inspect {}: {e}", from.display()))?;
        if ft.is_dir() {
            copy_tree(&from, &to)?;
        } else if ft.is_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
            }
            std::fs::copy(&from, &to)
                .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

fn backup_tree_if_missing(root: &Path, rel: &str) -> Result<(), String> {
    let src = root.join(rel);
    if !src.is_dir() {
        return Ok(());
    }
    let dst = backup_dir(root).join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
    }
    copy_tree(&src, &dst)
}

fn restore_tree_or_remove(root: &Path, rel: &str) -> Result<(), String> {
    let target = root.join(rel);
    let backup = backup_dir(root).join(rel);
    if backup.is_dir() {
        remove_path(&target)?;
        copy_tree(&backup, &target)
    } else {
        remove_path(&target)
    }
}

fn patch_rpgm_mz_main(text: &str) -> Result<String, String> {
    if text.contains("cheat/init/import.js") {
        return Ok(text.to_string());
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + 32);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && line.trim_start().starts_with("const scriptUrls = [") {
            if !line.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str("    \"cheat/init/import.js\",");
            out.push_str(nl);
            done = true;
        }
    }
    if !done {
        return Err("could not find `const scriptUrls = [` in js/main.js".into());
    }
    Ok(out)
}

fn patch_rpgm_mv_main(text: &str) -> Result<String, String> {
    if text.contains("cheat/init/import.js") {
        return Ok(text.to_string());
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + 160);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && line.trim_start().starts_with("PluginManager.setup($plugins);") {
            let indent: String = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            if !line.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str(&indent);
            out.push_str("// auto generated for cheat");
            out.push_str(nl);
            out.push_str(&indent);
            out.push_str("PluginManager._path = 'js/plugins/';");
            out.push_str(nl);
            out.push_str(&indent);
            out.push_str("PluginManager.loadScript('../../cheat/init/import.js');");
            out.push_str(nl);
            done = true;
        }
    }
    if !done {
        return Err("could not find `PluginManager.setup($plugins);` in js/main.js".into());
    }
    Ok(out)
}

fn apply_rpgm_cheat_ui(
    root: &Path,
    base: &Path,
    engine: EngineId,
    active: bool,
) -> Result<(), String> {
    let prefix = rel_prefix(root, base);
    let main_rel = format!("{prefix}js/main.js");
    let cheat_rel = format!("{prefix}cheat");
    let desc_rel = format!("{prefix}cheat-version-description.json");
    let main_path = root.join(&main_rel);
    let backup_main = backup_dir(root).join(&main_rel);

    if active {
        let text = std::fs::read_to_string(&main_path).map_err(|e| {
            format!(
                "cannot read {} (Cheat UI requires an unpacked js/main.js): {e}",
                main_path.display()
            )
        })?;
        let patched = match engine {
            EngineId::RpgMakerMv => patch_rpgm_mv_main(&text)?,
            EngineId::RpgMakerMz => patch_rpgm_mz_main(&text)?,
            _ => return Err("Cheat UI is only available for RPG Maker MV/MZ".into()),
        };
        // main.js backup also marks that Mima owns the Cheat UI install.
        // Only capture pre-existing files the first time; re-applying while
        // updating other cheats must not back up our own generated files.
        if !backup_main.is_file() {
            backup_tree_if_missing(root, &cheat_rel)?;
            backup_if_missing(root, &desc_rel)?;
            backup_if_missing(root, &main_rel)?;
        }

        let cheat_dir = root.join(&cheat_rel);
        remove_path(&cheat_dir)?;
        std::fs::create_dir_all(&cheat_dir)
            .map_err(|e| format!("cannot create folder {}: {e}", cheat_dir.display()))?;
        for (rel, data) in RPGM_CHEAT_UI_FILES {
            let path = cheat_dir.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
            }
            std::fs::write(&path, data)
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        let desc_path = root.join(&desc_rel);
        std::fs::write(&desc_path, RPGM_CHEAT_UI_VERSION_JSON)
            .map_err(|e| format!("cannot write {}: {e}", desc_path.display()))?;
        if patched != text {
            std::fs::write(&main_path, patched)
                .map_err(|e| format!("cannot write {}: {e}", main_path.display()))?;
        }
    } else if backup_main.is_file() {
        restore_or_remove(root, &main_rel)?;
        restore_tree_or_remove(root, &cheat_rel)?;
        restore_or_remove(root, &desc_rel)?;
    }
    Ok(())
}

fn apply_rpgm(root: &Path, engine: EngineId, installed: &[String]) -> Result<(), String> {
    let base = rpgm_base(root, engine)
        .ok_or_else(|| "cannot find the RPG Maker game folder".to_string())?;
    let prefix = rel_prefix(root, &base);
    let plugin_rel = format!("{prefix}js/plugins/{RPGM_PLUGIN_NAME}.js");
    let plugins_rel = format!("{prefix}js/plugins.js");
    let plugin_path = root.join(&plugin_rel);
    let plugins_path = root.join(&plugins_rel);
    let params = rpgm_params(installed);
    let any_active = params.iter().any(|(_, active)| *active);
    let cheat_ui_active = installed.iter().any(|id| id == "rpgm_cheat_ui");

    let original_plugins = std::fs::read_to_string(&plugins_path).ok();
    let mut parsed = match &original_plugins {
        Some(text) => Some(parse_plugins(text)?),
        None => None,
    };
    if let Some((items, _start, _end)) = parsed.as_mut() {
        if let Some(existing) = items
            .iter_mut()
            .find(|item| item.get("name").and_then(Value::as_str) == Some(RPGM_PLUGIN_NAME))
        {
            if any_active {
                if let Some(obj) = existing.as_object_mut() {
                    obj.insert("status".into(), Value::Bool(true));
                    obj.insert("description".into(), Value::String(RPGM_PLUGIN_DESC.into()));
                    let mut pmap = serde_json::Map::new();
                    for (k, v) in params {
                        pmap.insert(
                            k.to_string(),
                            Value::String(if v { "true" } else { "false" }.to_string()),
                        );
                    }
                    obj.insert("parameters".into(), Value::Object(pmap));
                }
            } else {
                // Keep the existing entry shape in case plugins.js was custom.
                if let Some(obj) = existing.as_object_mut() {
                    obj.insert("status".into(), Value::Bool(false));
                }
            }
        } else if any_active {
            let mut parameters = serde_json::Map::new();
            for (k, v) in params {
                parameters.insert(
                    k.to_string(),
                    Value::String(if v { "true" } else { "false" }.to_string()),
                );
            }
            items.push(json!({
                "name": RPGM_PLUGIN_NAME,
                "status": true,
                "description": RPGM_PLUGIN_DESC,
                "parameters": Value::Object(parameters),
            }));
        }
    }

    if any_active {
        // Only back up MimaCheats.js when it isn't already our generated file
        // (so uninstalling all cheats removes it instead of restoring an old
        // generated copy).
        let generated = std::fs::read_to_string(&plugin_path)
            .map(|text| text.contains("installed by Mima's Cheats tab"))
            .unwrap_or(false);
        if !generated {
            backup_if_missing(root, &plugin_rel)?;
        }
        backup_if_missing(root, &plugins_rel)?;
        if let Some(parent) = plugin_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create plugins folder: {e}"))?;
        }
        std::fs::write(&plugin_path, RPGM_JS)
            .map_err(|e| format!("cannot write {}: {e}", plugin_path.display()))?;
        if let Some((items, start, end)) = parsed {
            let text = original_plugins
                .as_deref()
                .ok_or_else(|| "plugins.js is missing".to_string())?;
            let out = render_plugins_js(text, &items, start, end);
            std::fs::write(&plugins_path, out)
                .map_err(|e| format!("cannot write {}: {e}", plugins_path.display()))?;
        } else {
            let header = format!(
                "// Generated by RPG Maker.\n// Do not edit this file directly.\nvar $plugins =\n[\n{}\n];\n",
                serde_json::to_string(&json!({
                    "name": RPGM_PLUGIN_NAME,
                    "status": true,
                    "description": RPGM_PLUGIN_DESC,
                    "parameters": params.iter().map(|(k, v)| (
                        (*k).to_string(),
                        Value::String(if *v { "true" } else { "false" }.to_string())
                    )).collect::<serde_json::Map<String, Value>>(),
                }))
                .unwrap_or_default()
            );
            std::fs::write(&plugins_path, header)
                .map_err(|e| format!("cannot write {}: {e}", plugins_path.display()))?;
        }
        apply_rpgm_cheat_ui(root, &base, engine, cheat_ui_active)?;
        return Ok(());
    }

    // No RPG Maker cheats active: remove our plugin entry and restore files.
    if let Some(original_text) = original_plugins.as_deref() {
        let (mut items, start, end) = parse_plugins(original_text)?;
        let before = items.len();
        items.retain(|item| item.get("name").and_then(Value::as_str) != Some(RPGM_PLUGIN_NAME));
        if items.len() != before {
            if items.is_empty() {
                let backup = backup_dir(root).join(&plugins_rel);
                if backup.is_file() {
                    std::fs::copy(&backup, &plugins_path).map_err(|e| {
                        format!("cannot restore {}: {e}", plugins_path.display())
                    })?;
                } else {
                    let out = render_plugins_js(original_text, &items, start, end);
                    std::fs::write(&plugins_path, out)
                        .map_err(|e| format!("cannot write {}: {e}", plugins_path.display()))?;
                }
            } else {
                let out = render_plugins_js(original_text, &items, start, end);
                std::fs::write(&plugins_path, out)
                    .map_err(|e| format!("cannot write {}: {e}", plugins_path.display()))?;
            }
        }
    }
    restore_or_remove(root, &plugin_rel)?;
    apply_rpgm_cheat_ui(root, &base, engine, cheat_ui_active)
}

fn render_renpy_script(installed: &[String]) -> Option<String> {
    let console = installed.iter().any(|id| id == "renpy_console");
    let skip = installed.iter().any(|id| id == "renpy_skip_unseen");
    let rollback = installed.iter().any(|id| id == "renpy_unlimited_rollback");
    if !console && !skip && !rollback {
        return None;
    }
    let mut lines = vec![
        "# Installed by Mima's Cheats tab.".to_string(),
        "# Remove these cheats in Mima or delete this generated file.".to_string(),
        "init 999 python:".to_string(),
    ];
    if console {
        lines.push("    config.console = True".to_string());
        lines.push("    config.developer = True".to_string());
    }
    if skip {
        lines.push("    _preferences.skip_unseen = True".to_string());
        lines.push("    _preferences.skip_after_choices = True".to_string());
        lines.push("    config.allow_skipping = True".to_string());
    }
    if rollback {
        lines.push("    config.rollback_enabled = True".to_string());
        lines.push("    config.rollback_length = 99999".to_string());
        lines.push("    config.hard_rollback_limit = 99999".to_string());
    }
    Some(format!("{}\n", lines.join("\n")))
}

fn apply_renpy(root: &Path, installed: &[String]) -> Result<(), String> {
    let game_dir = root.join("game");
    if !game_dir.is_dir() {
        return Err("cannot find the Ren'Py game/ folder".into());
    }

    // 0x52 URM cheat mod archive.
    if installed.iter().any(|id| id == "renpy_urm_mod") {
        let rpa_path = root.join(RENPY_URM_REL);
        let existing = std::fs::read(&rpa_path).ok();
        if existing.as_deref() != Some(RENPY_URM_RPA) {
            backup_if_missing(root, RENPY_URM_REL)?;
        }
        std::fs::write(&rpa_path, RENPY_URM_RPA)
            .map_err(|e| format!("cannot write {}: {e}", rpa_path.display()))?;
    } else {
        restore_or_remove(root, RENPY_URM_REL)?;
    }

    let rel = "game/mima_cheats.rpy";
    let rpyc_rel = "game/mima_cheats.rpyc";
    match render_renpy_script(installed) {
        Some(script) => {
            let path = root.join(rel);
            let generated = std::fs::read_to_string(&path)
                .map(|text| text.starts_with("# Installed by Mima's Cheats tab."))
                .unwrap_or(false);
            if !generated {
                backup_if_missing(root, rel)?;
                backup_if_missing(root, rpyc_rel)?;
            }
            // Remove a stale compiled script so the new cheat set takes effect.
            let rpyc = root.join(rpyc_rel);
            if rpyc.is_file() {
                let _ = std::fs::remove_file(&rpyc);
            }
            std::fs::write(&path, script)
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        None => {
            restore_or_remove(root, rel)?;
            restore_or_remove(root, rpyc_rel)?;
        }
    }
    Ok(())
}

/// Whether any installable cheat for `engine` matches a sidebar search term
/// (id, title, description, or note). Used by the Cheats game-history search.
pub fn catalog_matches(engine: EngineId, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    catalog(engine).iter().any(|def| {
        def.id.to_lowercase().contains(&query)
            || def.title.to_lowercase().contains(&query)
            || def.description.to_lowercase().contains(&query)
            || def.note.to_lowercase().contains(&query)
    })
}

/// List installable cheats for an engine with their current installed state.
pub fn available_cheats(root: &Path, engine: EngineId) -> Vec<CheatInfo> {
    let manifest = load_manifest(root);
    let installed: HashSet<&str> = manifest.installed.iter().map(String::as_str).collect();
    catalog(engine)
        .iter()
        .map(|def| CheatInfo {
            id: def.id,
            title: def.title,
            description: def.description,
            note: def.note,
            installed: installed.contains(def.id),
        })
        .collect()
}

/// Install one cheat for a game folder/engine.
pub fn install_cheat(root: &Path, engine: EngineId, cheat_id: &str) -> Result<(), String> {
    if !root.is_dir() {
        return Err(format!("game folder does not exist: {}", root.display()));
    }
    if !catalog(engine).iter().any(|def| def.id == cheat_id) {
        return Err(format!(
            "cheat `{cheat_id}` is not available for {}",
            engine.label()
        ));
    }
    let mut manifest = load_manifest(root);
    if manifest.installed.iter().any(|id| id == cheat_id) {
        return Ok(());
    }
    if cheat_id == "renpy_urm_mod" {
        // Back up whatever archive was there before Mima first installs URM.
        backup_if_missing(root, RENPY_URM_REL)?;
    }
    manifest.installed.push(cheat_id.to_string());
    match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => {
            apply_rpgm(root, engine, &manifest.installed)?
        }
        EngineId::RenPy => apply_renpy(root, &manifest.installed)?,
        _ => return Err("this engine has no installable cheats".into()),
    }
    save_manifest(root, &manifest)
}

/// Uninstall one cheat, updating the generated plugin/script and restoring
/// game files when no cheats remain installed.
pub fn uninstall_cheat(root: &Path, engine: EngineId, cheat_id: &str) -> Result<(), String> {
    if !root.is_dir() {
        return Err(format!("game folder does not exist: {}", root.display()));
    }
    if !catalog(engine).iter().any(|def| def.id == cheat_id) {
        return Err(format!(
            "cheat `{cheat_id}` is not available for {}",
            engine.label()
        ));
    }
    let mut manifest = load_manifest(root);
    let before = manifest.installed.len();
    manifest.installed.retain(|id| id != cheat_id);
    if manifest.installed.len() == before {
        return Ok(());
    }
    match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => apply_rpgm(root, engine, &manifest.installed)?,
        EngineId::RenPy => apply_renpy(root, &manifest.installed)?,
        _ => {}
    }
    save_manifest(root, &manifest)
}

/// Do a few engine-independent candidate paths hold a save file inside the
/// game folder? Returns the newest recognized save file, if any.
pub fn find_game_save_file(root: &Path) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    let dirs = [
        root.join("save"),
        root.join("Save"),
        root.join("saves"),
        root.join("Saves"),
        root.join("www").join("save"),
        root.join("www").join("Save"),
        root.join("game").join("saves"),
        root.join("game").join("save"),
    ];
    let mut found = Vec::new();
    for dir in &dirs {
        if dir.is_dir() {
            collect_save_candidates(dir, 0, &mut found);
        }
    }
    // Also check direct files in the game root (not full data trees).
    if let Ok(rd) = std::fs::read_dir(root) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() && is_root_save_candidate(&path) {
                found.push(path);
            }
        }
    }
    found.sort_by(|a, b| {
        let ma = std::fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = std::fs::metadata(b).and_then(|m| m.modified()).ok();
        mb.cmp(&ma)
            .then_with(|| a.to_string_lossy().cmp(&b.to_string_lossy()))
    });
    found.dedup();
    found.into_iter().next()
}

fn normalize_game_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn is_generic_game_token(raw: &str) -> bool {
    let trimmed = raw.trim();
    let norm = normalize_game_token(trimmed);
    if norm.len() < 4 || !trimmed.chars().any(|c| c.is_alphabetic()) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() > 1 && bytes[0] == b'v' && bytes[1].is_ascii_digit() {
        return true;
    }
    matches!(
        norm.as_str(),
        "game"
            | "games"
            | "data"
            | "www"
            | "bin"
            | "binaries"
            | "win64"
            | "win32"
            | "steam"
            | "xlibrary"
            | "demo"
            | "build"
            | "release"
            | "windows"
            | "linux"
            | "pc"
            | "mima"
            | "prefix"
            | "default"
            | "drivec"
            | "programfiles"
            | "programfilesx86"
            | "users"
            | "steamuser"
            | "localappdata"
            | "appdata"
            | "roaming"
            | "locallow"
            | "temp"
            | "saves"
            | "save"
    )
}

/// Collect normalized identifiers for a game: product/exe/folder names
/// (strong) and companies (weak, from Unity app.info).
fn collect_game_save_tokens(root: &Path) -> (HashSet<String>, HashSet<String>) {
    let mut strong = HashSet::new();
    let mut company = HashSet::new();
    let mut add_strong = |raw: &str| {
        if !is_generic_game_token(raw) {
            strong.insert(normalize_game_token(raw));
        }
    };
    let mut add_company = |raw: &str| {
        if !is_generic_game_token(raw) {
            let norm = normalize_game_token(raw);
            if norm.len() >= 3 {
                company.insert(norm);
            }
        }
    };
    if let Some(name) = root.file_name() {
        add_strong(&name.to_string_lossy());
    }
    let mut ancestor = root.parent();
    for _ in 0..2 {
        let Some(parent) = ancestor else { break };
        if let Some(name) = parent.file_name() {
            add_strong(&name.to_string_lossy());
        }
        ancestor = parent.parent();
    }
    for exe in crate::launcher::find_executables(root) {
        if let Some(stem) = exe.file_stem() {
            add_strong(&stem.to_string_lossy());
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with("_data") && name.len() > 5 {
                add_strong(&name[..name.len() - 5]);
                if let Ok(info) = std::fs::read_to_string(path.join("app.info")) {
                    let lines: Vec<&str> = info
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect();
                    if let Some(company_line) = lines.first() {
                        add_company(company_line);
                    }
                    if let Some(product_line) = lines.get(1) {
                        add_strong(product_line);
                    }
                }
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if let Some(name) = value.get("name").and_then(Value::as_str) {
                add_strong(name);
            }
            if let Some(title) = value
                .get("window")
                .and_then(|w| w.get("title"))
                .and_then(Value::as_str)
            {
                add_strong(title);
            }
        }
    }
    (strong, company)
}

fn prefix_component_score(
    component: &str,
    strong: &HashSet<String>,
    company: &HashSet<String>,
) -> i32 {
    let norm = normalize_game_token(component);
    if norm.len() < 3 {
        return 0;
    }
    if strong.contains(&norm) {
        return 12;
    }
    if company.contains(&norm) {
        return 2;
    }
    if norm.len() >= 6 {
        for token in strong {
            if token.len() >= 6 && (norm.starts_with(token) || norm.ends_with(token)) {
                return 5;
            }
        }
    }
    0
}

struct PrefixSaveCandidate {
    score: i32,
    mtime: u128,
    path: PathBuf,
}

fn prefix_save_file_score(path: &Path, path_score: i32) -> i32 {
    let mut score = path_score;
    let full = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if full.contains("/gamedata/runtime") {
        score += 18;
    }
    for marker in [
        "/save/",
        "/saves/",
        "/savedata/",
        "/save data/",
        "/saved games/",
        "/savefiles/",
        "/save_files/",
        "/slots/",
        "/persistent/",
    ] {
        if full.contains(marker) {
            score += 14;
        }
    }
    if full.contains("/runtime/") {
        score += 6;
    }
    for bad in [
        "/steamcloud",
        "/cielos_state",
        "/mediastate",
        "/cache/",
        "/logs/",
        "/crash",
        "/shadercache",
        "/settings/",
        "/config/",
        "/preferences/",
    ] {
        if full.contains(bad) {
            score -= 28;
        }
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "sav" | "rpgsave" | "rmmzsave" | "es3" | "ksd" | "kdt" | "save"
    ) {
        score += 8;
    }
    for needle in [
        "save",
        "autosave",
        "quicksave",
        "savegame",
        "progression",
        "progress",
        "slot",
        "player",
        "playerdata",
        "stats",
        "missions",
        "diary",
        "inventory",
        "world",
        "profile",
        "persistent",
        "file",
    ] {
        if stem.contains(needle) {
            score += 10;
            break;
        }
    }
    if stem == "progression"
        || stem.starts_with("save")
        || stem.starts_with("autosave")
        || stem.starts_with("slot")
    {
        score += 4;
    }
    for needle in [
        "config",
        "settings",
        "preferences",
        "manifest",
        "metadata",
        "state",
        "sync",
        "prewarm",
        "index",
        "cache",
        "readme",
    ] {
        if stem.contains(needle) {
            score -= 16;
            break;
        }
    }
    score
}

const PREFIX_SKIP_DIRS: &[&str] = &[
    "cache",
    "caches",
    "crashdumps",
    "shadercache",
    "gpucache",
    "logs",
    "temp",
    "tmp",
    "inetcache",
    "history",
    "microsoft",
    "windows",
    "dxvk",
    "nvidia",
    "connecteddevicesplatform",
    "packages",
    "programs",
    "comms",
    "templates",
    "google",
    "mozilla",
    "node_modules",
    "gtk-3.0",
    "gstreamer-1.0",
    "d3dscache",
];

fn walk_prefix_save_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    path_score: i32,
    strong_hit: bool,
    strong: &HashSet<String>,
    company: &HashSet<String>,
    out: &mut Vec<PrefixSaveCandidate>,
) {
    if depth > max_depth || out.len() >= 5000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let lower = name.to_ascii_lowercase();
            if PREFIX_SKIP_DIRS.contains(&lower.as_str()) {
                continue;
            }
            let component_score = prefix_component_score(&name, strong, company);
            let child_score = path_score + component_score;
            let child_strong = strong_hit || component_score >= 5;
            walk_prefix_save_dir(
                &entry.path(),
                depth + 1,
                max_depth,
                child_score,
                child_strong,
                strong,
                company,
                out,
            );
        } else if file_type.is_file() && strong_hit {
            let path = entry.path();
            if !is_save_candidate(&path) {
                continue;
            }
            let score = prefix_save_file_score(&path, path_score);
            let mtime = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            out.push(PrefixSaveCandidate {
                score,
                mtime,
                path,
            });
        }
    }
}

/// Find the game's most likely save file inside a Wine/Proton prefix. Matches
/// product/folder/executable (and Unity `app.info`) names against AppData,
/// Documents, Saved Games and ProgramData paths, then prefers save-like files
/// over config/state/log files. Used when a Windows game stores saves outside
/// its install folder (e.g. `AppData/LocalLow/<Company>/<Game>`).
pub fn find_game_save_file_in_prefix(game_root: &Path, prefix: &Path) -> Option<PathBuf> {
    if !game_root.is_dir() || !prefix.is_dir() {
        return None;
    }
    let prefix_root = if prefix.join("drive_c").is_dir() {
        prefix.to_path_buf()
    } else if prefix.join("pfx").join("drive_c").is_dir() {
        prefix.join("pfx")
    } else {
        return None;
    };
    let (strong, company) = collect_game_save_tokens(game_root);
    if strong.is_empty() {
        return None;
    }
    let mut found: Vec<PrefixSaveCandidate> = Vec::new();
    let users_dir = prefix_root.join("drive_c").join("users");
    if let Ok(users) = std::fs::read_dir(&users_dir) {
        for user in users.flatten() {
            let Ok(file_type) = user.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let user_root = user.path();
            for sub in [
                "AppData/LocalLow",
                "AppData/Roaming",
                "AppData/Local",
                "Documents",
                "My Documents",
                "Saved Games",
            ] {
                let base = user_root.join(sub);
                if base.is_dir() {
                    walk_prefix_save_dir(
                        &base,
                        0,
                        7,
                        0,
                        false,
                        &strong,
                        &company,
                        &mut found,
                    );
                }
            }
        }
    }
    let program_data = prefix_root.join("drive_c").join("ProgramData");
    if program_data.is_dir() {
        walk_prefix_save_dir(
            &program_data,
            0,
            6,
            0,
            false,
            &strong,
            &company,
            &mut found,
        );
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.mtime.cmp(&a.mtime))
            .then_with(|| a.path.cmp(&b.path))
    });
    found.dedup_by(|a, b| a.path == b.path);
    found.into_iter().next().map(|candidate| candidate.path)
}

fn collect_save_candidates(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 2 || out.len() >= 200 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') || name == "cache" || name == "backup" {
                continue;
            }
            collect_save_candidates(&path, depth + 1, out);
        } else if ft.is_file() && is_save_candidate(&path) {
            out.push(path);
        }
    }
}

fn is_es3_text_candidate(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut head = [0u8; 8192];
    let Ok(n) = file.read(&mut head) else {
        return false;
    };
    let text = String::from_utf8_lossy(&head[..n]);
    crate::es3_save::looks_like_es3_bytes(text.as_bytes())
}

fn is_save_candidate(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "persistent" {
        return true;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "json" | "sav" | "es3" | "ksd" | "kdt" | "rpgsave" | "rmmzsave" | "save" | "hi" | "cfg"
    ) {
        return true;
    }
    let is_script = ext.len() == 3
        && ext.starts_with('s')
        && ext[1..].bytes().all(|b| b.is_ascii_digit());
    if is_script {
        return true;
    }
    if ext == "txt" || ext.is_empty() {
        return is_es3_text_candidate(path);
    }
    false
}

fn is_root_save_candidate(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "es3" | "sav" | "rpgsave" | "rmmzsave" | "ksd" | "kdt" | "save"
    ) {
        return true;
    }
    if ext == "txt" || ext.is_empty() {
        return is_es3_text_candidate(path);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{EngineId, detect_engine};
    use std::time::SystemTime;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-cheats-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_rpgm_mv(root: &Path) {
        std::fs::create_dir_all(root.join("www/data")).unwrap();
        std::fs::create_dir_all(root.join("www/js/plugins")).unwrap();
        std::fs::write(root.join("www/data/System.json"), "{}").unwrap();
        std::fs::write(root.join("www/js/rpg_core.js"), "// core").unwrap();
        std::fs::write(
            root.join("www/js/plugins.js"),
            "// Generated by RPG Maker.\n// Do not edit this file directly.\nvar $plugins =\n[\n{\"name\":\"Existing\",\"status\":true,\"description\":\"\",\"parameters\":{}}\n];\n",
        )
        .unwrap();
    }

    #[test]
    fn renpy_urm_mod_installs_alone_and_restores_preexisting_archive() {
        let root = temp_dir("renpy-urm");
        std::fs::create_dir_all(root.join("game")).unwrap();
        std::fs::create_dir_all(root.join("renpy")).unwrap();
        std::fs::write(root.join("game/script.rpy"), "label start:\n    return\n").unwrap();

        install_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        let rpa = root.join("game/0x52_URM.rpa");
        assert_eq!(std::fs::read(&rpa).unwrap(), RENPY_URM_RPA);
        // No .rpy wrapper is created when only the archive cheat is active.
        assert!(!root.join("game/mima_cheats.rpy").exists());
        uninstall_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        assert!(!rpa.exists());

        // A pre-existing archive is backed up and restored on uninstall.
        std::fs::write(&rpa, b"user archive").unwrap();
        install_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        assert_eq!(std::fs::read(&rpa).unwrap(), RENPY_URM_RPA);
        uninstall_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        assert_eq!(std::fs::read(&rpa).unwrap(), b"user archive");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rpgm_cheats_install_update_and_uninstall_cleanly() {
        let root = temp_dir("rpgm");
        make_rpgm_mv(&root);
        assert_eq!(detect_engine(&root), EngineId::RpgMakerMv);
        let plugins_path = root.join("www/js/plugins.js");
        let original = std::fs::read_to_string(&plugins_path).unwrap();

        let list = available_cheats(&root, EngineId::RpgMakerMv);
        assert_eq!(list.len(), 5);
        assert!(list.iter().all(|c| !c.installed));

        install_cheat(&root, EngineId::RpgMakerMv, "rpgm_cheat_menu").unwrap();
        let js = std::fs::read_to_string(root.join("www/js/plugins/MimaCheats.js")).unwrap();
        assert!(js.contains("MimaCheats"));
        let text = std::fs::read_to_string(&plugins_path).unwrap();
        let (items, _, _) = parse_plugins(&text).unwrap();
        let entry = items
            .iter()
            .find(|p| p["name"] == "MimaCheats")
            .expect("MimaCheats plugin entry");
        assert_eq!(entry["status"], true);
        assert_eq!(entry["parameters"]["cheatMenu"], "true");
        assert_eq!(entry["parameters"]["walkThrough"], "false");
        assert_eq!(items.len(), 2);

        install_cheat(&root, EngineId::RpgMakerMv, "rpgm_no_encounters").unwrap();
        install_cheat(&root, EngineId::RpgMakerMv, "rpgm_no_encounters").unwrap();
        let text = std::fs::read_to_string(&plugins_path).unwrap();
        let (items, _, _) = parse_plugins(&text).unwrap();
        let entry = items
            .iter()
            .find(|p| p["name"] == "MimaCheats")
            .unwrap();
        assert_eq!(entry["parameters"]["cheatMenu"], "true");
        assert_eq!(entry["parameters"]["noEncounters"], "true");
        assert_eq!(items.len(), 2);
        let installed: Vec<&str> = available_cheats(&root, EngineId::RpgMakerMv)
            .iter()
            .filter(|c| c.installed)
            .map(|c| c.id)
            .collect();
        assert_eq!(installed, vec!["rpgm_cheat_menu", "rpgm_no_encounters"]);

        uninstall_cheat(&root, EngineId::RpgMakerMv, "rpgm_cheat_menu").unwrap();
        let text = std::fs::read_to_string(&plugins_path).unwrap();
        let (items, _, _) = parse_plugins(&text).unwrap();
        let entry = items
            .iter()
            .find(|p| p["name"] == "MimaCheats")
            .unwrap();
        assert_eq!(entry["parameters"]["cheatMenu"], "false");
        assert_eq!(entry["parameters"]["noEncounters"], "true");
        // Generated plugin still exists while any cheat is active.
        assert!(root.join("www/js/plugins/MimaCheats.js").is_file());

        uninstall_cheat(&root, EngineId::RpgMakerMv, "rpgm_no_encounters").unwrap();
        assert_eq!(std::fs::read_to_string(&plugins_path).unwrap(), original);
        assert!(!root.join("www/js/plugins/MimaCheats.js").exists());
        assert!(!root.join(".mima/cheats/manifest.json").exists());
        // Original files were backed up under .mima/cheats/backup.
        assert_eq!(
            std::fs::read_to_string(root.join(".mima/cheats/backup/www/js/plugins.js")).unwrap(),
            original
        );
        assert!(install_cheat(&root, EngineId::RpgMakerMv, "bogus").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rpgm_cheat_ui_installs_mz_and_restores_original_files() {
        let root = temp_dir("cheat-ui-mz");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("data/System.json"), "{}").unwrap();
        std::fs::write(root.join("js/rmmz_core.js"), "// core").unwrap();
        let main_path = root.join("js/main.js");
        let original_main = "const scriptUrls = [\n    \"js/libs/pixi.js\",\n    \"js/rmmz_core.js\"\n];\n";
        std::fs::write(&main_path, original_main).unwrap();
        // Pre-existing user Cheat UI files must be backed up and restored.
        std::fs::create_dir_all(root.join("cheat")).unwrap();
        std::fs::write(root.join("cheat/custom.txt"), "user custom").unwrap();
        std::fs::write(root.join("cheat-version-description.json"), "{\"version\":\"old\"}").unwrap();
        std::fs::write(
            root.join("js/plugins.js"),
            "var $plugins = [{\"name\":\"Other\",\"status\":true,\"description\":\"\",\"parameters\":{}}];\n",
        )
        .unwrap();

        install_cheat(&root, EngineId::RpgMakerMz, "rpgm_cheat_ui").unwrap();
        let main = std::fs::read_to_string(&main_path).unwrap();
        assert!(main.contains("    \"cheat/init/import.js\",\n    \"js/libs/pixi.js\","));
        assert_eq!(main.matches("cheat/init/import.js").count(), 1);
        assert_eq!(
            std::fs::read(root.join("cheat/cheat.js")).unwrap(),
            RPGM_CHEAT_UI_FILES[1].1
        );
        assert!(root.join("cheat/init/import.js").is_file());
        assert_eq!(
            std::fs::read(root.join("cheat-version-description.json")).unwrap(),
            RPGM_CHEAT_UI_VERSION_JSON
        );
        assert!(!root.join("cheat/custom.txt").exists());
        assert!(!root.join("js/plugins/MimaCheats.js").exists());
        // Install another RPG Maker cheat; Cheat UI stays installed once.
        install_cheat(&root, EngineId::RpgMakerMz, "rpgm_walk_through").unwrap();
        let main = std::fs::read_to_string(&main_path).unwrap();
        assert_eq!(main.matches("cheat/init/import.js").count(), 1);
        assert!(root.join("js/plugins/MimaCheats.js").is_file());

        uninstall_cheat(&root, EngineId::RpgMakerMz, "rpgm_cheat_ui").unwrap();
        assert_eq!(std::fs::read_to_string(&main_path).unwrap(), original_main);
        assert_eq!(
            std::fs::read_to_string(root.join("cheat/custom.txt")).unwrap(),
            "user custom"
        );
        assert!(!root.join("cheat/cheat.js").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("cheat-version-description.json")).unwrap(),
            "{\"version\":\"old\"}"
        );
        // The unrelated MimaCheats plugin is still active and untouched.
        assert!(root.join("js/plugins/MimaCheats.js").is_file());
        uninstall_cheat(&root, EngineId::RpgMakerMz, "rpgm_walk_through").unwrap();
        assert!(!root.join("js/plugins/MimaCheats.js").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rpgm_cheat_ui_installs_mv_and_removes_its_files() {
        let root = temp_dir("cheat-ui-mv");
        std::fs::create_dir_all(root.join("www/data")).unwrap();
        std::fs::create_dir_all(root.join("www/js")).unwrap();
        std::fs::write(root.join("www/data/System.json"), "{}").unwrap();
        std::fs::write(root.join("www/js/rpg_core.js"), "// core").unwrap();
        let main_path = root.join("www/js/main.js");
        let original_main = "var $plugins = [];\nPluginManager.setup($plugins);\n";
        std::fs::write(&main_path, original_main).unwrap();

        install_cheat(&root, EngineId::RpgMakerMv, "rpgm_cheat_ui").unwrap();
        let main = std::fs::read_to_string(&main_path).unwrap();
        assert!(main.contains(
            "PluginManager.setup($plugins);\n// auto generated for cheat\nPluginManager._path = 'js/plugins/';\nPluginManager.loadScript('../../cheat/init/import.js');\n"
        ));
        assert!(root.join("www/cheat/init/import.js").is_file());
        assert!(root.join("www/cheat/cheat.css").is_file());
        assert!(root.join("www/cheat-version-description.json").is_file());
        // Calling install again is idempotent.
        install_cheat(&root, EngineId::RpgMakerMv, "rpgm_cheat_ui").unwrap();
        assert_eq!(
            std::fs::read_to_string(&main_path)
                .unwrap()
                .matches("cheat/init/import.js")
                .count(),
            1
        );

        uninstall_cheat(&root, EngineId::RpgMakerMv, "rpgm_cheat_ui").unwrap();
        assert_eq!(std::fs::read_to_string(&main_path).unwrap(), original_main);
        assert!(!root.join("www/cheat").exists());
        assert!(!root.join("www/cheat-version-description.json").exists());
        assert!(!root.join(".mima/cheats/manifest.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rpgm_main_patch_helpers_preserve_crlf_and_skip_existing_marker() {
        let mz = "const scriptUrls = [\r\n    \"js/rmmz_core.js\"\r\n];\r\n";
        let patched = patch_rpgm_mz_main(mz).unwrap();
        assert!(patched.starts_with("const scriptUrls = [\r\n    \"cheat/init/import.js\",\r\n"));
        assert_eq!(patch_rpgm_mz_main(&patched).unwrap(), patched);
        let mv = "PluginManager.setup($plugins);\r\n";
        let patched_mv = patch_rpgm_mv_main(mv).unwrap();
        assert!(patched_mv.contains("PluginManager.loadScript('../../cheat/init/import.js');\r\n"));
        assert_eq!(patch_rpgm_mv_main(&patched_mv).unwrap(), patched_mv);
        assert!(patch_rpgm_mz_main("no marker").is_err());
        assert!(patch_rpgm_mv_main("no marker").is_err());
    }

    #[test]
    fn rpgm_mz_uses_root_js_and_keeps_other_plugins() {
        let root = temp_dir("mz");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("data/System.json"), "{}").unwrap();
        std::fs::write(root.join("js/rmmz_core.js"), "// core").unwrap();
        std::fs::write(
            root.join("js/plugins.js"),
            "var $plugins = [{\"name\":\"Other\",\"status\":true,\"description\":\"\",\"parameters\":{}}];\n",
        )
        .unwrap();
        assert_eq!(detect_engine(&root), EngineId::RpgMakerMz);
        install_cheat(&root, EngineId::RpgMakerMz, "rpgm_walk_through").unwrap();
        install_cheat(&root, EngineId::RpgMakerMz, "rpgm_max_gold_start").unwrap();
        let js = std::fs::read_to_string(root.join("js/plugins/MimaCheats.js")).unwrap();
        assert!(js.contains("walkThrough"));
        assert!(js.contains("maxGoldStart"));
        let text = std::fs::read_to_string(root.join("js/plugins.js")).unwrap();
        let (items, _, _) = parse_plugins(&text).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["name"], "Other");
        uninstall_cheat(&root, EngineId::RpgMakerMz, "rpgm_walk_through").unwrap();
        uninstall_cheat(&root, EngineId::RpgMakerMz, "rpgm_max_gold_start").unwrap();
        let text = std::fs::read_to_string(root.join("js/plugins.js")).unwrap();
        let (items, _, _) = parse_plugins(&text).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "Other");
        assert!(!root.join("js/plugins/MimaCheats.js").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renpy_cheats_install_update_and_remove_script() {
        let root = temp_dir("renpy");
        std::fs::create_dir_all(root.join("game")).unwrap();
        std::fs::create_dir_all(root.join("renpy")).unwrap();
        std::fs::write(root.join("game/script.rpy"), "label start:\n    return\n").unwrap();
        assert_eq!(detect_engine(&root), EngineId::RenPy);

        let list = available_cheats(&root, EngineId::RenPy);
        assert_eq!(list.len(), 4);
        assert!(list.iter().any(|c| c.id == "renpy_urm_mod"));
        install_cheat(&root, EngineId::RenPy, "renpy_console").unwrap();
        let script = std::fs::read_to_string(root.join("game/mima_cheats.rpy")).unwrap();
        assert!(script.contains("init 999 python:"));
        assert!(script.contains("config.console = True"));
        assert!(!script.contains("skip_unseen"));
        // Simulate Ren'Py compiling the script, then updating it.
        std::fs::write(root.join("game/mima_cheats.rpyc"), "stale compiled script").unwrap();

        install_cheat(&root, EngineId::RenPy, "renpy_skip_unseen").unwrap();
        assert!(!root.join("game/mima_cheats.rpyc").exists());
        install_cheat(&root, EngineId::RenPy, "renpy_unlimited_rollback").unwrap();
        let script = std::fs::read_to_string(root.join("game/mima_cheats.rpy")).unwrap();
        assert!(script.contains("config.console = True"));
        assert!(script.contains("_preferences.skip_unseen = True"));
        assert!(script.contains("config.rollback_length = 99999"));
        assert_eq!(
            available_cheats(&root, EngineId::RenPy)
                .iter()
                .filter(|c| c.installed)
                .count(),
            3
        );

        // URM archive installs independently of the generated .rpy script.
        install_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        let rpa = root.join("game/0x52_URM.rpa");
        assert!(rpa.is_file());
        assert_eq!(std::fs::read(&rpa).unwrap(), RENPY_URM_RPA);
        assert!(RENPY_URM_RPA.starts_with(b"RPA-2.0"));
        uninstall_cheat(&root, EngineId::RenPy, "renpy_urm_mod").unwrap();
        assert!(!rpa.exists());

        uninstall_cheat(&root, EngineId::RenPy, "renpy_console").unwrap();
        let script = std::fs::read_to_string(root.join("game/mima_cheats.rpy")).unwrap();
        assert!(!script.contains("config.console"));
        assert!(script.contains("skip_unseen"));
        assert!(script.contains("rollback_length"));

        uninstall_cheat(&root, EngineId::RenPy, "renpy_skip_unseen").unwrap();
        std::fs::write(root.join("game/mima_cheats.rpyc"), "compiled").unwrap();
        uninstall_cheat(&root, EngineId::RenPy, "renpy_unlimited_rollback").unwrap();
        assert!(!root.join("game/mima_cheats.rpy").exists());
        assert!(!root.join("game/mima_cheats.rpyc").exists());
        assert!(!root.join(".mima/cheats/manifest.json").exists());
        assert!(install_cheat(&root, EngineId::RenPy, "rpgm_cheat_menu").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_unity_save_inside_wine_prefix() {
        let dir = temp_dir("prefix-save");
        let game = dir.join("Project Exhibitionist/v3.0.1 Steam");
        std::fs::create_dir_all(game.join("Project Exhibitionist_Data")).unwrap();
        std::fs::write(
            game.join("Project Exhibitionist_Data/app.info"),
            "JoystickyLabs\nProject Exhibitionist",
        )
        .unwrap();
        std::fs::write(game.join("Project Exhibitionist.exe"), b"MZ").unwrap();

        let prefix = dir.join("prefix");
        let app = prefix.join(
            "drive_c/users/steamuser/AppData/LocalLow/JoystickyLabs/Project Exhibitionist",
        );
        let runtime = app.join("ProjectExhibitionist/GameData/Runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("missions.json"), "{\"missions\":[]}").unwrap();
        std::fs::write(runtime.join("progression.json"), "{\"level\":3}").unwrap();
        std::fs::write(runtime.join("story_progress.json"), "{\"version\":1}").unwrap();
        std::fs::create_dir_all(app.join("SteamCloud/76561197960287930")).unwrap();
        std::fs::write(
            app.join("SteamCloud/76561197960287930/state.json"),
            "{\"format\":1}",
        )
        .unwrap();
        std::fs::create_dir_all(app.join("CielOS_State")).unwrap();
        std::fs::write(
            app.join("CielOS_State/phone-media-sync.json"),
            "{\"photos\":[]}",
        )
        .unwrap();
        // An unrelated company/game in the same prefix must not be chosen.
        let other = prefix.join(
            "drive_c/users/steamuser/AppData/LocalLow/OtherStudio/OtherGame",
        );
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("save.json"), "{}").unwrap();

        // The game folder itself has no save; the prefix scan finds the
        // ProjectExhibitionist runtime progression save.
        assert!(find_game_save_file(&game).is_none());
        assert_eq!(
            find_game_save_file_in_prefix(&game, &prefix),
            Some(runtime.join("progression.json"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_engines_have_no_cheat_catalog() {
        let root = temp_dir("unsupported");
        assert!(available_cheats(&root, EngineId::Unsupported).is_empty());
        assert!(available_cheats(&root, EngineId::Kirikiri).is_empty());
        assert!(install_cheat(&root, EngineId::Unsupported, "anything").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_save_files_in_common_game_folders() {
        let root = temp_dir("find-save");
        make_rpgm_mv(&root);
        std::fs::create_dir_all(root.join("www/save")).unwrap();
        let save = root.join("www/save/file1.rpgsave");
        std::fs::write(&save, "{}").unwrap();
        assert_eq!(find_game_save_file(&root), Some(save.clone()));

        let renpy = temp_dir("find-renpy");
        std::fs::create_dir_all(renpy.join("game/saves")).unwrap();
        let save2 = renpy.join("game/saves/1-1-LT1.save");
        std::fs::write(&save2, "not-real").unwrap();
        assert_eq!(find_game_save_file(&renpy), Some(save2));

        let es3 = temp_dir("find-es3");
        std::fs::create_dir_all(es3.join("Save")).unwrap();
        let save3 = es3.join("Save/Save1.txt");
        std::fs::write(
            &save3,
            r#"{"gold":{"__type":"System.Int32,mscorlib","value":5}}"#,
        )
        .unwrap();
        assert_eq!(find_game_save_file(&es3), Some(save3));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&renpy);
        let _ = std::fs::remove_dir_all(&es3);
    }
}
