//! Built-in tiny RPG Maker MV demo game for `mima --demo`.
//!
//! Generates a self-contained game in a per-session temporary folder so a new
//! tester can try extraction, translation, image OCR and apply/undo without
//! owning a game or leaving demo files, caches, translations or project
//! entries behind after Mima closes.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 640×240 demo menu image with baked-in Japanese text for testing OCR and
/// image-text translation.
const DEMO_IMAGE: &[u8] = include_bytes!("../assets/demo_menu.png");

const DEMO_DIR_PREFIX: &str = "mima-demo-";

/// Create a fresh temporary demo game session under `~/.config/Mima/demo-sessions`.
/// Returns the game root folder (`.../mima-demo-<pid>-<nanos>/Mima Demo Game`)
/// to pass to `open_path`; the whole session folder is removed by
/// [`remove_demo_session`]. Keeping sessions under config (not TMPDIR) avoids
/// Nix shells giving every launch a different private temp directory.
pub fn create_demo_session() -> Result<PathBuf> {
    let sessions = crate::config_dir()
        .context("cannot locate Mima config directory")?
        .join("demo-sessions");
    create_demo_session_in(&sessions)
}

fn create_demo_session_in(sessions: &Path) -> Result<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let session = sessions.join(format!(
        "{DEMO_DIR_PREFIX}{}-{stamp}",
        std::process::id()
    ));
    let dir = session.join("Mima Demo Game");
    write_demo_game(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

/// Remove the temporary session folder that holds `game_root`.
pub fn remove_demo_session(game_root: &Path) {
    let Some(session) = game_root.parent() else {
        return;
    };
    let is_session = session
        .file_name()
        .map(|n| n.to_string_lossy().starts_with(DEMO_DIR_PREFIX))
        .unwrap_or(false);
    if is_session {
        let _ = std::fs::remove_dir_all(session);
        if let Some(parent) = session.parent() {
            if parent
                .file_name()
                .map(|n| n == "demo-sessions")
                .unwrap_or(false)
            {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
}

/// Locate the session directory and owner pid from a demo project/game path.
pub fn demo_session_info(path: &str) -> Option<(PathBuf, u32)> {
    let p = Path::new(path);
    for ancestor in p.ancestors() {
        let Some(name) = ancestor.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(DEMO_DIR_PREFIX) else {
            continue;
        };
        let Some(pid) = rest.split('-').next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        return Some((ancestor.to_path_buf(), pid));
    }
    None
}

/// True when a process with `pid` is still alive (Linux `/proc` check).
pub fn demo_pid_live(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// True for paths belonging to the temporary demo sessions or the legacy
/// persistent `~/.config/Mima/demo-game` fixture.
pub fn is_demo_artifact_path(path: &str) -> bool {
    let p = Path::new(path);
    if p.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .starts_with(DEMO_DIR_PREFIX)
    }) {
        return true;
    }
    crate::config_dir()
        .map(|cfg| p.starts_with(cfg.join("demo-game")))
        .unwrap_or(false)
}

/// Remove leftover demo files from older builds and crashed demo sessions.
/// Safe to call on every Mima startup; currently live demo sessions are kept.
pub fn cleanup_stale_demo_artifacts() {
    let current = std::process::id();
    if let Some(cfg) = crate::config_dir() {
        let legacy = cfg.join("demo-game");
        if legacy.is_dir() {
            let _ = std::fs::remove_dir_all(legacy);
        }
        let sessions = cfg.join("demo-sessions");
        clean_session_entries(&sessions, current);
        let _ = std::fs::remove_dir(&sessions);
    }

    // Older builds put sessions directly under temp_dir, which under Nix is
    // a per-invocation `/tmp/nix-shell.XXXXXX`. Check all known spots so a
    // demo started in one terminal is cleaned by Mima started in another.
    let temp = std::env::temp_dir();
    clean_session_entries(&temp, current);
    let tmp = Path::new("/tmp");
    if temp != tmp {
        clean_session_entries(tmp, current);
        if let Ok(entries) = std::fs::read_dir(tmp) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with("nix-shell.") {
                    continue;
                }
                let path = entry.path();
                if path.is_dir() {
                    clean_session_entries(&path, current);
                }
            }
        }
    }
}

fn clean_session_entries(dir: &Path, current_pid: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix(DEMO_DIR_PREFIX) else {
            continue;
        };
        let Some(pid) = rest.split('-').next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == current_pid || demo_pid_live(pid) {
            continue;
        }
        let _ = std::fs::remove_dir_all(entry.path());
    }
}

/// Write the built-in demo game under `dir`. Missing files are created;
/// existing files are left alone so applied translations and user edits are
/// preserved.
pub fn write_demo_game(dir: &Path) -> Result<()> {
    for (rel, value) in demo_json_files() {
        let path = dir.join(rel);
        if path.is_file() {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let mut bytes = serde_json::to_vec_pretty(&value)?;
        bytes.push(b'\n');
        std::fs::write(&path, bytes)
            .with_context(|| format!("write demo file {}", path.display()))?;
    }

    write_if_missing(
        dir,
        "www/js/rpg_core.js",
        b"// Mima demo game stub. Only the data files are used for translation tests.\n",
    )?;

    let plugins = json!([
        {
            "name": "MimaDemoWindow",
            "status": true,
            "description": "Demo plugin parameters for translation testing.",
            "parameters": {
                "WindowTitle": "冒険者手帳",
                "Choices": "[\"冒険を続ける\",\"宿屋で休む\"]"
            }
        }
    ]);
    let plugins_js = format!(
        "// Mima demo plugin parameters.\nvar $plugins = {};\n",
        serde_json::to_string(&plugins)?
    );
    write_if_missing(dir, "www/js/plugins.js", plugins_js.as_bytes())?;

    write_if_missing(
        dir,
        "www/index.html",
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Mima Demo Game</title></head>\n<body><p>Mima Demo Game — RPG Maker MV data fixture.</p></body></html>\n"
            .as_bytes(),
    )?;

    write_if_missing(
        dir,
        "www/bookshelf/冒険者の手帳.txt",
        "冒険者の心得\n\
         その一、相手の出方を見てから動け。\n\
         その二、宿代はきちんと払え。\n\
         その三、肉まんは分けて食べるとうまい。\n"
            .as_bytes(),
    )?;

    write_if_missing(dir, "www/img/pictures/demo_menu.png", DEMO_IMAGE)?;
    Ok(())
}

fn write_if_missing(dir: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(rel);
    if path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(&path, bytes).with_context(|| format!("write demo file {}", path.display()))
}

fn demo_json_files() -> Vec<(&'static str, Value)> {
    let system = json!({
        "gameTitle": "ミマ・デモ・クエスト ～翻訳テストの館～",
        "currencyUnit": "ゴールド",
        "elements": ["", "炎", "氷", "雷", "闇", "光"],
        "skillTypes": ["", "魔法", "必殺技"],
        "weaponTypes": ["", "剣", "杖", "弓"],
        "armorTypes": ["", "服", "鎧", "盾"],
        "equipTypes": ["", "武器", "盾", "頭", "胴", "装飾品"],
        "terms": {
            "basic": ["", "レベル", "HP", "MP", "TP", "EXP", "所持金"],
            "commands": [
                "", "戦う", "逃げる", "アイテム", "スキル", "装備",
                "ステータス", "セーブ", "終了"
            ],
            "params": [
                "", "最大HP", "最大MP", "攻撃力", "防御力",
                "魔法力", "魔法防御", "敏捷性", "運"
            ],
            "messages": {
                "alwaysDash": "常時ダッシュ",
                "commandRemember": "コマンド記憶",
                "victory": "やったー！勝った！",
                "defeat": "敗北した……",
                "obtainExp": "%1 の経験値を獲得！",
                "obtainGold": "%1 ゴールドを手に入れた！",
                "obtainItem": "%1 を手に入れた！",
                "levelUp": "%1 はレベル %2 に上がった！",
                "useItem": "%1 は %2 を使った！",
                "action": "%1 の攻撃！",
                "escapeStart": "%1 は逃げ出した！",
                "escapeFailure": "しかし、逃げられなかった！"
            }
        },
        "switches": ["", "宿屋に泊まった", "ボスを倒した"],
        "variables": ["", "所持金", "進行度"]
    });

    let actors = json!([
        null,
        {
            "id": 1,
            "name": "リオ",
            "nickname": "見習い勇者",
            "profile": "村を守るために旅立った見習い勇者。\nまだ剣の持ち方もあやしい。",
            "faceName": "Actor1",
            "characterName": "Actor1",
            "battlerName": "Actor1_1"
        },
        {
            "id": 2,
            "name": "ミミ",
            "nickname": "図書係の魔女",
            "profile": "古い魔導書を読みすぎて、\nちょっと口が悪い魔女。",
            "faceName": "Actor2",
            "characterName": "Actor2",
            "battlerName": "Actor2_1"
        },
        {
            "id": 3,
            "name": "ダン",
            "nickname": "宿屋の主人",
            "profile": "料理の腕は一流だが、\n宿代にはうるさい。",
            "faceName": "Actor3",
            "characterName": "Actor3",
            "battlerName": "Actor3_1"
        }
    ]);

    let classes = json!([
        null,
        {
            "id": 1,
            "name": "見習い勇者",
            "description": "剣と根性で何とかする職業。",
            "note": ""
        }
    ]);

    let skills = json!([
        null,
        {
            "id": 1,
            "name": "やけくそ斬り",
            "description": "勢いだけで振り回す斬撃。\nたまに自分も痛い目を見る。",
            "message1": "リオは %1 を繰り出した！",
            "message2": "%1 に %2 のダメージ！"
        },
        {
            "id": 2,
            "name": "ぽかぽかヒール",
            "description": "ぬくもりで傷をいやす魔法。\nなぜか少し眠くなる。",
            "message1": "%1 は %2 を唱えた！"
        }
    ]);

    let items = json!([
        null,
        {
            "id": 1,
            "name": "ほかほか肉まん",
            "description": "食べると元気が出る、\n宿屋特製の肉まん。",
            "note": ""
        },
        {
            "id": 2,
            "name": "怪しい薬草",
            "description": "見た目は草。たぶん毒ではない。",
            "note": ""
        },
        {
            "id": 3,
            "name": "勇者のひらめき",
            "description": "大事なことを一瞬だけ思い出す。",
            "note": ""
        }
    ]);

    let weapons = json!([
        null,
        {
            "id": 1,
            "name": "ひのきの棒",
            "description": "どこにでもある木の棒。\n意外と折れない。",
            "wtypeId": 1
        }
    ]);

    let armors = json!([
        null,
        {
            "id": 1,
            "name": "ぬくぬく毛布",
            "description": "防御力よりも暖かさ重視。",
            "atypeId": 1
        }
    ]);

    let states = json!([
        null,
        {
            "id": 1,
            "name": "混乱",
            "message1": "%1 は混乱している！",
            "message2": "%1 はあちこちに攻撃した！",
            "message3": "",
            "message4": "%1 は正気に戻った！"
        }
    ]);

    let enemies = json!([
        null,
        {
            "id": 1,
            "name": "いたずらスライム",
            "battlerName": "Slime",
            "note": ""
        },
        {
            "id": 2,
            "name": "魔王サタン",
            "battlerName": "Demon",
            "note": ""
        }
    ]);

    let troops = json!([
        null,
        {
            "id": 1,
            "name": "いたずらスライム軍団",
            "members": [{"enemyId": 1, "x": 300, "y": 300, "hidden": false}],
            "pages": [{
                "list": [
                    {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "いたずらスライム"]},
                    {"code": 401, "indent": 0, "parameters": ["ぷるぷる……（威嚇しているつもり）"]},
                    {"code": 401, "indent": 0, "parameters": ["でもちょっとかわいい。"]},
                    {"code": 0, "indent": 0, "parameters": []}
                ]
            }]
        }
    ]);

    let common_events = json!([
        null,
        {
            "id": 1,
            "name": "宿屋のイベント",
            "trigger": 0,
            "switchId": 1,
            "list": [
                {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "宿屋の主人ダン"]},
                {"code": 401, "indent": 0, "parameters": ["いらっしゃい。一泊２０ゴールドだよ。"]},
                {"code": 102, "indent": 0, "parameters": [["泊まる", "やめておく"], 0, 0, 2, 0]},
                {"code": 402, "indent": 0, "parameters": [0, "泊まる"]},
                {"code": 401, "indent": 0, "parameters": ["まいどあり！ぐっすり眠れよ。"]},
                {"code": 0, "indent": 0, "parameters": []},
                {"code": 402, "indent": 0, "parameters": [1, "やめておく"]},
                {"code": 401, "indent": 0, "parameters": ["あら、そうかい。またおいで。"]},
                {"code": 0, "indent": 0, "parameters": []}
            ]
        }
    ]);

    let map_infos = json!([
        null,
        {"id": 1, "name": "始まりの村", "parentId": 0, "order": 1, "expanded": false},
        {"id": 2, "name": "魔王の洞窟", "parentId": 0, "order": 2, "expanded": false}
    ]);

    let map001_event1_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "村人A"]},
        {"code": 401, "indent": 0, "parameters": ["おお、旅の人！よく来たな。"]},
        {"code": 401, "indent": 0, "parameters": ["この村の奥に魔王が棲む洞窟があるのじゃ。"]},
        {"code": 102, "indent": 0, "parameters": [["引き受ける", "ちょっと考える"], 0, 0, 2, 0]},
        {"code": 402, "indent": 0, "parameters": [0, "引き受ける"]},
        {"code": 401, "indent": 0, "parameters": ["頼もしいのう！報酬は肉まん三個じゃ！"]},
        {"code": 0, "indent": 0, "parameters": []},
        {"code": 402, "indent": 0, "parameters": [1, "ちょっと考える"]},
        {"code": 401, "indent": 0, "parameters": ["まあ、ゆっくり考えていけ。"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map001_event1 = json!({
        "id": 1,
        "name": "村人A",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 0,
                "characterName": "People1",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map001_event1_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map001_event2_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "ミミ"]},
        {"code": 401, "indent": 0, "parameters": ["あんた、その装備で魔王に挑むつもり？"]},
        {"code": 401, "indent": 0, "parameters": ["まずは宿屋で装備を整えなさいよ。"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map001_event2 = json!({
        "id": 2,
        "name": "看板娘ミミ",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 1,
                "characterName": "People2",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map001_event2_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map001 = json!({
        "autoplayBgm": true,
        "autoplayBgs": false,
        "battleback1Name": "",
        "battleback2Name": "",
        "bgm": {"name": "Town1", "pan": 0, "pitch": 100, "volume": 90},
        "bgs": {"name": "", "pan": 0, "pitch": 100, "volume": 90},
        "disableDashing": false,
        "displayName": "始まりの村",
        "encounterList": [],
        "encounterStep": 30,
        "height": 13,
        "note": "",
        "parallaxLoopX": false,
        "parallaxLoopY": false,
        "parallaxName": "",
        "parallaxShow": true,
        "parallaxSx": 0,
        "parallaxSy": 0,
        "scrollType": 0,
        "specifyBattleback": false,
        "tilesetId": 1,
        "width": 17,
        "events": [null, map001_event1, map001_event2]
    });

    let map002_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "魔王サタン"]},
        {"code": 401, "indent": 0, "parameters": ["よくぞここまで辿り着いたな、勇者よ。"]},
        {"code": 401, "indent": 0, "parameters": ["だが、お前の旅もここで終わりだ！"]},
        {"code": 102, "indent": 0, "parameters": [["降伏する", "立ち向かう"], 0, 0, 2, 0]},
        {"code": 402, "indent": 0, "parameters": [0, "降伏する"]},
        {"code": 401, "indent": 0, "parameters": ["賢明な判断だ……と思ったか！"]},
        {"code": 0, "indent": 0, "parameters": []},
        {"code": 402, "indent": 0, "parameters": [1, "立ち向かう"]},
        {"code": 401, "indent": 0, "parameters": ["ほう、やる気だな。かかってこい！"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map002_event1 = json!({
        "id": 1,
        "name": "魔王サタン",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 0,
                "characterName": "Monster",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map002_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map002 = json!({
        "autoplayBgm": true,
        "autoplayBgs": false,
        "battleback1Name": "",
        "battleback2Name": "",
        "bgm": {"name": "Dungeon1", "pan": 0, "pitch": 100, "volume": 90},
        "bgs": {"name": "", "pan": 0, "pitch": 100, "volume": 90},
        "disableDashing": false,
        "displayName": "魔王の洞窟",
        "encounterList": [],
        "encounterStep": 30,
        "height": 13,
        "note": "",
        "parallaxLoopX": false,
        "parallaxLoopY": false,
        "parallaxName": "",
        "parallaxShow": true,
        "parallaxSx": 0,
        "parallaxSy": 0,
        "scrollType": 0,
        "specifyBattleback": false,
        "tilesetId": 2,
        "width": 17,
        "events": [null, map002_event1]
    });

    vec![
        ("www/data/System.json", system),
        ("www/data/Actors.json", actors),
        ("www/data/Classes.json", classes),
        ("www/data/Skills.json", skills),
        ("www/data/Items.json", items),
        ("www/data/Weapons.json", weapons),
        ("www/data/Armors.json", armors),
        ("www/data/States.json", states),
        ("www/data/Enemies.json", enemies),
        ("www/data/Troops.json", troops),
        ("www/data/CommonEvents.json", common_events),
        ("www/data/MapInfos.json", map_infos),
        ("www/data/Map001.json", map001),
        ("www/data/Map002.json", map002),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-demo-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn demo_session_is_temporary_and_removed() {
        let base = temp_dir("session-base");
        let root = create_demo_session_in(&base.join("demo-sessions")).unwrap();
        let session = root.parent().unwrap().to_path_buf();
        assert!(session
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(DEMO_DIR_PREFIX));
        assert!(root.join("www/data/System.json").is_file());
        let project_path = root.join("www").to_string_lossy().into_owned();
        assert!(is_demo_artifact_path(&project_path));
        let (found_session, pid) = demo_session_info(&project_path).unwrap();
        assert_eq!(found_session, session);
        assert_eq!(pid, std::process::id());
        remove_demo_session(&root);
        assert!(!session.exists());
        assert!(!base.join("demo-sessions").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cleanup_removes_only_dead_demo_sessions() {
        let base = temp_dir("cleanup");
        let dead = base.join("mima-demo-4294967295-1");
        std::fs::create_dir_all(&dead).unwrap();
        let live_pid = std::process::id();
        let live = base.join(format!("mima-demo-{live_pid}-2"));
        std::fs::create_dir_all(&live).unwrap();
        let unrelated = base.join("keep-me");
        std::fs::create_dir_all(&unrelated).unwrap();
        clean_session_entries(&base, live_pid);
        assert!(!dead.exists());
        assert!(live.exists());
        assert!(unrelated.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn demo_game_extracts_and_roundtrips_apply_undo() {
        let dir = temp_dir("extract");
        write_demo_game(&dir).unwrap();
        let root = dir.join("www");
        assert!(root.join("data/System.json").is_file());
        assert!(root.join("js/rpg_core.js").is_file());
        assert_eq!(crate::detect_engine(&root), crate::EngineId::RpgMakerMv);

        let table = crate::extract_rpgm(&root).unwrap();
        assert!(
            table.strings.len() > 60,
            "demo should have plenty of strings, got {}",
            table.strings.len()
        );
        let keys: Vec<&str> = table.strings.iter().map(|s| s.key.as_str()).collect();
        assert!(keys.contains(&"System.json#gameTitle"));
        assert!(keys.contains(&"Map001.json#e1/p0/i1"));
        assert!(keys.contains(&"Map002.json#e1/p0/c7"));
        assert!(keys.contains(&"CommonEvents.json#1/c3"));
        assert!(keys.contains(&"Actors.json#1/name"));
        assert!(keys.contains(&"js/plugins.js#p0/WindowTitle"));
        assert!(keys.iter().any(|k| k.starts_with("bookshelf/")));

        let image = std::fs::read(root.join("img/pictures/demo_menu.png")).unwrap();
        assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(crate::images::scan_image_assets(&root)
            .iter()
            .any(|a| a.rel_path == "img/pictures/demo_menu.png"));

        let backup = dir.join("backup");
        let before = std::fs::read(root.join("data/Map001.json")).unwrap();
        crate::apply_rpgm(
            &root,
            &[
                ("Map001.json#displayName".into(), "Demo Village".into()),
                (
                    "Map001.json#e1/p0/i1".into(),
                    "Oh, traveler! Welcome.".into(),
                ),
            ],
            &backup,
        )
        .unwrap();
        let after: Value =
            serde_json::from_slice(&std::fs::read(root.join("data/Map001.json")).unwrap())
                .unwrap();
        assert_eq!(after["displayName"], "Demo Village");
        crate::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(
            std::fs::read(root.join("data/Map001.json")).unwrap(),
            before
        );

        let marker = root.join("data/Actors.json");
        let modified = b"{\"kept\":true}".to_vec();
        std::fs::write(&marker, &modified).unwrap();
        write_demo_game(&dir).unwrap();
        assert_eq!(std::fs::read(&marker).unwrap(), modified);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
