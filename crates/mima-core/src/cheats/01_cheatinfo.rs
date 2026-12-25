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
const RENPY_URM_RPA: &[u8] = include_bytes!("../../assets/cheats/0x52_URM.rpa");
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
        include_bytes!("../../assets/cheats/rpgm-cheat-ui/cheat/cheat.css"),
    ),
    (
        "cheat.js",
        include_bytes!("../../assets/cheats/rpgm-cheat-ui/cheat/cheat.js"),
    ),
    (
        "init/import.js",
        include_bytes!("../../assets/cheats/rpgm-cheat-ui/cheat/init/import.js"),
    ),
    (
        "LICENSES.txt",
        include_bytes!("../../assets/cheats/rpgm-cheat-ui/cheat/LICENSES.txt"),
    ),
];
const RPGM_CHEAT_UI_VERSION_JSON: &[u8] =
    include_bytes!("../../assets/cheats/rpgm-cheat-ui/cheat-version-description.json");

fn catalog(engine: EngineId) -> &'static [CheatDef] {
    match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => RPGM_CHEATS,
        EngineId::RenPy => RENPY_CHEATS,
        EngineId::TyranoScript => TYRANO_CHEATS,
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

