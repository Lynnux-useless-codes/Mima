//! Engine-specific installable cheats for the Cheats tab.
//!
//! RPG Maker MV/MZ cheats install one `MimaCheats.js` plugin (registered in
//! `js/plugins.js`) whose flags select the enabled features. Ren'Py cheats
//! install a small `game/mima_cheats.rpy` init file. Installed state and
//! original-file backups live under `<game>/.mima/cheats/` so uninstalling
//! restores the game files.

use crate::adapter::EngineId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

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
    restore_or_remove(root, &plugin_rel)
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
        assert_eq!(list.len(), 4);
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
