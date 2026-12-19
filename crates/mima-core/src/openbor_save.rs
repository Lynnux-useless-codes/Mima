//! OpenBOR save data support for the Save Editor.
//!
//! OpenBOR 4.0 build 7612 stores several fixed C structs in `Saves/`:
//! - `<pak>.sav`: one or more `s_savelevel` records (native continue data)
//! - `<pak>.hi`: `s_savescore` high-score table
//! - `<pak>.cfg`: `s_savedata` engine settings
//! - `<pak>.s00`, `.s01`, ...: generated script files with `setglobalvar`
//!   calls and `changemodelproperty` model-select flags.
//!
//! The binary formats are little-endian and use the struct layouts from the
//! exact OpenBOR commit shipped with the game (`632699c`).

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use serde_json::{Map, Number, Value};
use std::fmt;

pub const SAVELEVEL_SIZE: usize = 265_104;
pub const HIGHSCORE_SIZE: usize = 544;
pub const CONFIG_SIZE: usize = 324;
pub const CV_SAVED_GAME_OLD: u32 = 0x0003_3747;
pub const CV_HIGH_SCORE: u32 = 0x0003_3747;
pub const CONFIG_COMPATIBLE_VERSION: u32 = 0x0003_3748;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenBorKind {
    LevelSelect,
    HighScore,
    Config,
    Script,
}

#[derive(Clone, PartialEq, Eq)]
pub struct OpenBorSaveMeta {
    pub kind: OpenBorKind,
    pub original_bytes: Vec<u8>,
}

impl fmt::Debug for OpenBorSaveMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenBorSaveMeta")
            .field("kind", &self.kind)
            .field("original_bytes", &self.original_bytes.len())
            .finish()
    }
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn rd_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn wr_f32(b: &mut [u8], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn read_fixed_string(buf: &[u8], off: usize, cap: usize) -> String {
    let slice = &buf[off..off + cap];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(cap);
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn write_fixed_string(
    buf: &mut [u8],
    off: usize,
    cap: usize,
    new: &str,
    field: &str,
) -> Result<(), String> {
    if new.as_bytes().contains(&0) {
        return Err(format!("{field} cannot contain NUL bytes"));
    }
    if new.len() >= cap {
        return Err(format!(
            "{field} is too long: {} bytes (max {})",
            new.len(),
            cap - 1
        ));
    }
    let dst = &mut buf[off..off + cap];
    dst.fill(0);
    dst[..new.len()].copy_from_slice(new.as_bytes());
    Ok(())
}

fn value_u64(v: &Value, field: &str, max: u64) -> Result<u64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    let u = n
        .as_u64()
        .or_else(|| n.as_i64().and_then(|i| if i >= 0 { Some(i as u64) } else { None }))
        .ok_or_else(|| format!("{field} must be a non-negative integer"))?;
    if u > max {
        return Err(format!("{field} is out of range (max {max})"));
    }
    Ok(u)
}

fn value_i64(v: &Value, field: &str) -> Result<i64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    n.as_i64()
        .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
        .ok_or_else(|| format!("{field} is out of range"))
}

fn set_u32(buf: &mut [u8], off: usize, v: &Value, field: &str) -> Result<(), String> {
    let n = value_u64(v, field, u32::MAX as u64)?;
    wr_u32(buf, off, n as u32);
    Ok(())
}

fn set_i32(buf: &mut [u8], off: usize, v: &Value, field: &str) -> Result<(), String> {
    let n = value_i64(v, field)?;
    if n < i32::MIN as i64 || n > i32::MAX as i64 {
        return Err(format!("{field} is out of range for a 32-bit integer"));
    }
    wr_i32(buf, off, n as i32);
    Ok(())
}

fn set_str(buf: &mut [u8], off: usize, cap: usize, v: &Value, field: &str) -> Result<(), String> {
    let Value::String(s) = v else {
        return Err(format!("{field} must be a string"));
    };
    // Leave unchanged fields byte-for-byte alone (some structs have trailing
    // bytes after the NUL terminator that OpenBOR ignores).
    if read_fixed_string(buf, off, cap) == *s {
        return Ok(());
    }
    write_fixed_string(buf, off, cap, s, field)
}

fn set_array_u32(
    buf: &mut [u8],
    off: usize,
    cap: usize,
    v: &Value,
    field: &str,
) -> Result<(), String> {
    let Value::Array(arr) = v else {
        return Err(format!("{field} must be an array"));
    };
    if arr.len() > cap {
        return Err(format!("{field} has at most {cap} entries"));
    }
    for (i, item) in arr.iter().enumerate() {
        set_u32(buf, off + i * 4, item, &format!("{field}[{i}]"))?;
    }
    Ok(())
}

fn set_array_i32(
    buf: &mut [u8],
    off: usize,
    cap: usize,
    v: &Value,
    field: &str,
) -> Result<(), String> {
    let Value::Array(arr) = v else {
        return Err(format!("{field} must be an array"));
    };
    if arr.len() > cap {
        return Err(format!("{field} has at most {cap} entries"));
    }
    for (i, item) in arr.iter().enumerate() {
        set_i32(buf, off + i * 4, item, &format!("{field}[{i}]"))?;
    }
    Ok(())
}

fn set_array_str(
    buf: &mut [u8],
    off: usize,
    cap: usize,
    slen: usize,
    v: &Value,
    field: &str,
) -> Result<(), String> {
    let Value::Array(arr) = v else {
        return Err(format!("{field} must be an array"));
    };
    if arr.len() > cap {
        return Err(format!("{field} has at most {cap} entries"));
    }
    for (i, item) in arr.iter().enumerate() {
        set_str(
            buf,
            off + i * slen,
            slen,
            item,
            &format!("{field}[{i}]"),
        )?;
    }
    Ok(())
}

// ── Detection ──────────────────────────────────────────────────────────────

fn looks_like_levels(bytes: &[u8]) -> bool {
    if bytes.len() < SAVELEVEL_SIZE || bytes.len() % SAVELEVEL_SIZE != 0 {
        return false;
    }
    let count = bytes.len() / SAVELEVEL_SIZE;
    if count == 0 || count > 64 {
        return false;
    }
    let ver = rd_u32(bytes, 0);
    if ver != 0 && ver != CV_SAVED_GAME_OLD {
        return false;
    }
    let name = read_fixed_string(bytes, 4, 50);
    !name.trim().is_empty() && name.bytes().all(|b| b >= 0x20 && b != 0x7f)
}

fn looks_like_highscore(bytes: &[u8]) -> bool {
    bytes.len() == HIGHSCORE_SIZE && rd_u32(bytes, 0) == CV_HIGH_SCORE
}

fn looks_like_config(bytes: &[u8]) -> bool {
    bytes.len() == CONFIG_SIZE && rd_u32(bytes, 0) == CONFIG_COMPATIBLE_VERSION
}

fn looks_like_script(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed = text.trim_start();
    if !trimmed.starts_with("void main") {
        return false;
    }
    if !text.contains("setglobalvar(") && !text.contains("changemodelproperty(") {
        return false;
    }
    // OpenBOR's generated save script only contains a main() with simple calls.
    text.lines().all(|line| {
        let t = line.trim();
        t.is_empty()
            || t == "}"
            || t.starts_with("void main")
            || t.starts_with("setglobalvar(")
            || t.starts_with("changemodelproperty(")
    })
}

pub fn detect(bytes: &[u8]) -> Option<OpenBorKind> {
    if looks_like_levels(bytes) {
        Some(OpenBorKind::LevelSelect)
    } else if looks_like_highscore(bytes) {
        Some(OpenBorKind::HighScore)
    } else if looks_like_config(bytes) {
        Some(OpenBorKind::Config)
    } else if looks_like_script(bytes) {
        Some(OpenBorKind::Script)
    } else {
        None
    }
}

// ── Level select save (.sav, s_savelevel array) ────────────────────────────

const SL_DNAME: usize = 4;
const SL_LEVEL: usize = 56;
const SL_STAGE: usize = 60;
const SL_PLIVES: usize = 64;
const SL_PCREDITS: usize = 80;
const SL_PSCORES: usize = 96;
const SL_CREDITS: usize = 112;
const SL_TIMES: usize = 116;
const SL_WHICHSET: usize = 120;
const SL_FLAG: usize = 124;
const SL_PNAME: usize = 128;
const SL_PSPAWNHP: usize = 328;
const SL_PSPAWNMP: usize = 344;
const SL_PWEAP: usize = 360;
const SL_PCOLOUR: usize = 376;
const SL_SELECTFLAG: usize = 392;
const SL_ALLOWSELECT: usize = 396;
const SL_SELECTMUSIC: usize = 1420;
const SL_SELECTBG: usize = 1932;
const SL_SELECTLOAD: usize = 2444;
const SL_SELECTLOADCOUNT: usize = 264588;
const SL_SKIPSELECT: usize = 264592;

fn level_record_to_json(rec: &[u8]) -> Value {
    let mut m = Map::new();
    m.insert(
        "dName".into(),
        Value::String(read_fixed_string(rec, SL_DNAME, 50)),
    );
    for (name, off) in [
        ("level", SL_LEVEL),
        ("stage", SL_STAGE),
        ("credits", SL_CREDITS),
        ("times_completed", SL_TIMES),
        ("which_set", SL_WHICHSET),
    ] {
        m.insert(name.into(), Value::from(rd_u32(rec, off)));
    }
    for (name, off, signed) in [
        ("flag", SL_FLAG, true),
        ("selectFlag", SL_SELECTFLAG, true),
    ] {
        if signed {
            m.insert(name.into(), Value::from(rd_i32(rec, off)));
        } else {
            m.insert(name.into(), Value::from(rd_u32(rec, off)));
        }
    }
    let uarr = |off: usize| -> Value {
        Value::Array((0..4).map(|i| Value::from(rd_u32(rec, off + i * 4))).collect())
    };
    let iarr = |off: usize| -> Value {
        Value::Array((0..4).map(|i| Value::from(rd_i32(rec, off + i * 4))).collect())
    };
    let sarr = |off: usize, slen: usize| -> Value {
        Value::Array(
            (0..4)
                .map(|i| Value::String(read_fixed_string(rec, off + i * slen, slen)))
                .collect(),
        )
    };
    m.insert("pLives".into(), uarr(SL_PLIVES));
    m.insert("pCredits".into(), uarr(SL_PCREDITS));
    m.insert("pScores".into(), uarr(SL_PSCORES));
    m.insert("pName".into(), sarr(SL_PNAME, 50));
    m.insert("pSpawnhealth".into(), iarr(SL_PSPAWNHP));
    m.insert("pSpawnmp".into(), iarr(SL_PSPAWNMP));
    m.insert("pWeapnum".into(), iarr(SL_PWEAP));
    m.insert("pColourmap".into(), iarr(SL_PCOLOUR));
    m.insert(
        "allowSelectArgs".into(),
        Value::String(read_fixed_string(rec, SL_ALLOWSELECT, 1024)),
    );
    m.insert(
        "selectMusic".into(),
        Value::String(read_fixed_string(rec, SL_SELECTMUSIC, 512)),
    );
    m.insert(
        "selectBackground".into(),
        Value::String(read_fixed_string(rec, SL_SELECTBG, 512)),
    );
    let count = rd_i32(rec, SL_SELECTLOADCOUNT).clamp(0, 512) as usize;
    let mut last = 0usize;
    for i in 0..512 {
        let off = SL_SELECTLOAD + i * 512;
        if rec[off] != 0 {
            last = i + 1;
        }
    }
    let load_len = count.max(last);
    m.insert(
        "selectLoad".into(),
        Value::Array(
            (0..load_len)
                .map(|i| {
                    Value::String(read_fixed_string(rec, SL_SELECTLOAD + i * 512, 512))
                })
                .collect(),
        ),
    );
    m.insert("selectLoadCount".into(), Value::from(rd_i32(rec, SL_SELECTLOADCOUNT)));
    m.insert(
        "selectSkipSelect".into(),
        Value::String(read_fixed_string(rec, SL_SKIPSELECT, 512)),
    );
    Value::Object(m)
}

fn levels_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_levels(bytes) {
        return Err("not an OpenBOR level-select save".into());
    }
    let count = bytes.len() / SAVELEVEL_SIZE;
    let mut root = Map::new();
    for i in 0..count {
        let rec = &bytes[i * SAVELEVEL_SIZE..(i + 1) * SAVELEVEL_SIZE];
        root.insert(format!("record_{i}"), level_record_to_json(rec));
    }
    Ok(Value::Object(root))
}

fn sync_level_record(rec: &mut [u8], obj: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in obj {
        match key.as_str() {
            "dName" => set_str(rec, SL_DNAME, 50, v, "dName")?,
            "level" => set_u32(rec, SL_LEVEL, v, "level")?,
            "stage" => set_u32(rec, SL_STAGE, v, "stage")?,
            "credits" => set_u32(rec, SL_CREDITS, v, "credits")?,
            "times_completed" => set_u32(rec, SL_TIMES, v, "times_completed")?,
            "which_set" => set_u32(rec, SL_WHICHSET, v, "which_set")?,
            "flag" => set_i32(rec, SL_FLAG, v, "flag")?,
            "selectFlag" => set_i32(rec, SL_SELECTFLAG, v, "selectFlag")?,
            "pLives" => set_array_u32(rec, SL_PLIVES, 4, v, "pLives")?,
            "pCredits" => set_array_u32(rec, SL_PCREDITS, 4, v, "pCredits")?,
            "pScores" => set_array_u32(rec, SL_PSCORES, 4, v, "pScores")?,
            "pName" => set_array_str(rec, SL_PNAME, 4, 50, v, "pName")?,
            "pSpawnhealth" => set_array_i32(rec, SL_PSPAWNHP, 4, v, "pSpawnhealth")?,
            "pSpawnmp" => set_array_i32(rec, SL_PSPAWNMP, 4, v, "pSpawnmp")?,
            "pWeapnum" => set_array_i32(rec, SL_PWEAP, 4, v, "pWeapnum")?,
            "pColourmap" => set_array_i32(rec, SL_PCOLOUR, 4, v, "pColourmap")?,
            "allowSelectArgs" => set_str(rec, SL_ALLOWSELECT, 1024, v, "allowSelectArgs")?,
            "selectMusic" => set_str(rec, SL_SELECTMUSIC, 512, v, "selectMusic")?,
            "selectBackground" => set_str(rec, SL_SELECTBG, 512, v, "selectBackground")?,
            "selectLoad" => set_array_str(rec, SL_SELECTLOAD, 512, 512, v, "selectLoad")?,
            "selectLoadCount" => set_i32(rec, SL_SELECTLOADCOUNT, v, "selectLoadCount")?,
            "selectSkipSelect" => set_str(rec, SL_SKIPSELECT, 512, v, "selectSkipSelect")?,
            other => return Err(format!("unsupported OpenBOR .sav field {other:?}")),
        }
    }
    Ok(())
}

// ── High scores (.hi, s_savescore) ─────────────────────────────────────────

fn highscore_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_highscore(bytes) {
        return Err("not an OpenBOR high-score file".into());
    }
    let mut m = Map::new();
    m.insert(
        "highsc".into(),
        Value::Array(
            (0..10)
                .map(|i| Value::from(rd_u32(bytes, 4 + i * 4)))
                .collect(),
        ),
    );
    m.insert(
        "hscoren".into(),
        Value::Array(
            (0..10)
                .map(|i| Value::String(read_fixed_string(bytes, 44 + i * 50, 50)))
                .collect(),
        ),
    );
    Ok(Value::Object(m))
}

fn sync_highscore(out: &mut [u8], map: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in map {
        match key.as_str() {
            "highsc" => {
                let Value::Array(arr) = v else {
                    return Err("highsc must be an array".into());
                };
                if arr.len() > 10 {
                    return Err("highsc has at most 10 entries".into());
                }
                for (i, item) in arr.iter().enumerate() {
                    set_u32(out, 4 + i * 4, item, &format!("highsc[{i}]"))?;
                }
            }
            "hscoren" => {
                let Value::Array(arr) = v else {
                    return Err("hscoren must be an array".into());
                };
                if arr.len() > 10 {
                    return Err("hscoren has at most 10 entries".into());
                }
                for (i, item) in arr.iter().enumerate() {
                    set_str(out, 44 + i * 50, 50, item, &format!("hscoren[{i}]"))?;
                }
            }
            other => return Err(format!("unsupported OpenBOR .hi field {other:?}")),
        }
    }
    Ok(())
}

// ── Engine settings (.cfg, s_savedata) ─────────────────────────────────────

const CFG_FIELDS: &[(&str, usize)] = &[
    ("gamma", 4),
    ("brightness", 8),
    ("soundvol", 12),
    ("usemusic", 16),
    ("musicvol", 20),
    ("effectvol", 24),
    ("usejoy", 28),
    ("mode", 32),
    ("windowpos", 36),
    ("showtitles", 264),
    ("videoNTSC", 268),
    ("swfilter", 272),
    ("logo", 276),
    ("uselog", 280),
    ("debuginfo", 284),
    ("fullscreen", 288),
    ("stretch", 292),
    ("vsync", 304),
    ("fpslimit", 308),
    ("usegl", 312),
    ("hwfilter", 320),
];

fn config_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_config(bytes) {
        return Err("not an OpenBOR config file".into());
    }
    let mut m = Map::new();
    for (name, off) in CFG_FIELDS {
        m.insert((*name).into(), Value::from(rd_i32(bytes, *off)));
    }
    m.insert(
        "keys".into(),
        Value::Array(
            (0..4)
                .map(|p| {
                    Value::Array(
                        (0..13)
                            .map(|k| Value::from(rd_i32(bytes, 40 + (p * 13 + k) * 4)))
                            .collect(),
                    )
                })
                .collect(),
        ),
    );
    m.insert(
        "joyrumble".into(),
        Value::Array((0..4).map(|i| Value::from(rd_i32(bytes, 248 + i * 4))).collect()),
    );
    m.insert(
        "screen".into(),
        Value::Array(vec![Value::Array(vec![
            Value::from(rd_i32(bytes, 296)),
            Value::from(rd_i32(bytes, 300)),
        ])]),
    );
    m.insert(
        "hwscale".into(),
        Number::from_f64(rd_f32(bytes, 316) as f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    Ok(Value::Object(m))
}

fn sync_config(out: &mut [u8], map: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in map {
        let mut known = false;
        for (name, off) in CFG_FIELDS {
            if key == name {
                set_i32(out, *off, v, key)?;
                known = true;
                break;
            }
        }
        if known {
            continue;
        }
        match key.as_str() {
            "keys" => {
                let Value::Array(players) = v else {
                    return Err("keys must be an array".into());
                };
                if players.len() > 4 {
                    return Err("keys has at most 4 players".into());
                }
                for (p, row) in players.iter().enumerate() {
                    let Value::Array(row) = row else {
                        return Err(format!("keys[{p}] must be an array"));
                    };
                    if row.len() > 13 {
                        return Err(format!("keys[{p}] has at most 13 buttons"));
                    }
                    for (k, item) in row.iter().enumerate() {
                        set_i32(
                            out,
                            40 + (p * 13 + k) * 4,
                            item,
                            &format!("keys[{p}][{k}]"),
                        )?;
                    }
                }
            }
            "joyrumble" => set_array_i32(out, 248, 4, v, "joyrumble")?,
            "screen" => {
                let Value::Array(rows) = v else {
                    return Err("screen must be an array".into());
                };
                if rows.len() > 1 {
                    return Err("screen has at most 1 row".into());
                }
                if let Some(first) = rows.first() {
                    let Value::Array(vals) = first else {
                        return Err("screen[0] must be an array".into());
                    };
                    if vals.len() > 2 {
                        return Err("screen[0] has at most 2 entries".into());
                    }
                    for (i, item) in vals.iter().enumerate() {
                        set_i32(out, 296 + i * 4, item, &format!("screen[0][{i}]"))?;
                    }
                }
            }
            "hwscale" => {
                let Value::Number(n) = v else {
                    return Err("hwscale must be a number".into());
                };
                let f = n
                    .as_f64()
                    .filter(|f| f.is_finite())
                    .ok_or_else(|| "hwscale must be finite".to_string())?;
                wr_f32(out, 316, f as f32);
            }
            other => return Err(format!("unsupported OpenBOR .cfg field {other:?}")),
        }
    }
    Ok(())
}

// ── Script globals + selectable models (.s00, .s01, ...) ───────────────────

#[derive(Clone, Debug)]
enum ScriptEntryKind {
    NamedGlobal(String),
    IndexedGlobal(i64),
    ModelSelect(String),
}

#[derive(Clone, Debug)]
struct ScriptEntry {
    kind: ScriptEntryKind,
    line_idx: usize,
    value_start: usize,
    value_end: usize,
    value: Value,
}

struct ScriptDoc {
    lines: Vec<String>,
    entries: Vec<ScriptEntry>,
    root: Value,
    newline: String,
    indent: String,
}

fn parse_script_string(s: &str) -> Result<(String, usize), String> {
    let bytes = s.as_bytes();
    if bytes.first().copied() != Some(b'"') {
        return Err("expected script string".into());
    }
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        let c = s[i..].chars().next().ok_or_else(|| "bad script string".to_string())?;
        i += c.len_utf8();
        if c == '"' {
            return Ok((out, i));
        }
        if c == '\\' && i < bytes.len() {
            let e = s[i..].chars().next().unwrap();
            i += e.len_utf8();
            match e {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                other => out.push(other),
            }
        } else {
            out.push(c);
        }
    }
    Err("unterminated script string".into())
}

fn escape_openbor_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn parse_script_literal(s: &str) -> Result<Value, String> {
    let t = s.trim();
    if t.starts_with('"') {
        let (val, used) = parse_script_string(t)?;
        if t[used..].trim().is_empty() {
            return Ok(Value::String(val));
        }
        return Err("unexpected trailing script string data".into());
    }
    if t == "NULL()" || t == "null()" {
        return Ok(Value::Null);
    }
    if let Ok(i) = t.parse::<i64>() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(u) = t.parse::<u64>() {
        return Ok(Value::Number(u.into()));
    }
    if let Ok(f) = t.parse::<f64>() {
        if let Some(n) = Number::from_f64(f) {
            return Ok(Value::Number(n));
        }
    }
    Err(format!("unsupported OpenBOR script value {t:?}"))
}

fn format_script_literal(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(escape_openbor_string(s)),
        Value::Null => Ok("NULL()".into()),
        Value::Bool(b) => Ok(if *b { "1".into() } else { "0".into() }),
        Value::Number(n) => {
            if n.is_f64() {
                Ok(format!("{:.6}", n.as_f64().unwrap_or(0.0)))
            } else {
                Ok(n.to_string())
            }
        }
        _ => Err("OpenBOR globals must be strings, numbers, booleans, or NULL".into()),
    }
}

fn find_call_end(line: &str, after_open: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = after_open;
    let mut depth = 1i32;
    let mut quote = false;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quote = false;
            }
        } else {
            match b {
                b'"' => quote = true,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn split_arg_ranges(line: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut seg_start = start;
    let mut i = start;
    let mut depth = 0i32;
    let mut quote = false;
    let mut escape = false;
    while i < end {
        let b = bytes[i];
        if quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quote = false;
            }
        } else {
            match b {
                b'"' => quote = true,
                b'(' => depth += 1,
                b')' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(trim_range(bytes, seg_start, i));
                    seg_start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    out.push(trim_range(bytes, seg_start, end));
    out
}

fn trim_range(bytes: &[u8], mut start: usize, mut end: usize) -> (usize, usize) {
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    (start, end)
}

fn parse_model_value(v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_i64().unwrap_or(0) != 0),
        _ => Err("model selectable value must be a boolean".into()),
    }
}

fn parse_script_doc(bytes: &[u8]) -> Result<ScriptDoc, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "OpenBOR script save is not UTF-8".to_string())?;
    let lines: Vec<String> = text.split_inclusive('\n').map(|s| s.to_string()).collect();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
    let indent = lines
        .iter()
        .find_map(|l| {
            let t = l.trim_start_matches([' ', '\t']);
            if t.starts_with("setglobalvar(") || t.starts_with("changemodelproperty(") {
                Some(l[..l.len() - t.len()].to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "\t".to_string());
    let mut entries = Vec::new();
    let mut globals = Map::new();
    let mut models = Map::new();

    for (line_idx, line) in lines.iter().enumerate() {
        let (keyword, arg_count, handler) = if line.contains("setglobalvar(") {
            ("setglobalvar", 2usize, 0u8)
        } else if line.contains("changemodelproperty(") {
            ("changemodelproperty", 3usize, 1u8)
        } else {
            continue;
        };
        let open = line.find(&format!("{keyword}(")).unwrap() + keyword.len() + 1;
        let Some(close) = find_call_end(line, open) else {
            continue;
        };
        let args = split_arg_ranges(line, open, close);
        if args.len() < arg_count {
            continue;
        }
        if handler == 0 {
            let (s0, e0) = args[0];
            let (s1, e1) = args[1];
            let raw_id = line[s0..e0].trim();
            let kind = if raw_id.starts_with('"') {
                let (name, used) = parse_script_string(raw_id)?;
                if !raw_id[used..].trim().is_empty() {
                    continue;
                }
                ScriptEntryKind::NamedGlobal(name)
            } else if let Ok(idx) = raw_id.parse::<i64>() {
                ScriptEntryKind::IndexedGlobal(idx)
            } else {
                continue;
            };
            let Ok(value) = parse_script_literal(&line[s1..e1]) else {
                continue;
            };
            let key = match &kind {
                ScriptEntryKind::NamedGlobal(n) => n.clone(),
                ScriptEntryKind::IndexedGlobal(i) => format!("[{i}]"),
                _ => unreachable!(),
            };
            if !value.is_null() {
                globals.insert(key, value.clone());
            }
            entries.push(ScriptEntry {
                kind,
                line_idx,
                value_start: s1,
                value_end: e1,
                value,
            });
        } else {
            let (s0, e0) = args[0];
            let (s1, e1) = args[1];
            let (s2, e2) = args[2];
            let raw_model = line[s0..e0].trim();
            if !raw_model.starts_with('"') {
                continue;
            }
            let Ok((name, used)) = parse_script_string(raw_model) else {
                continue;
            };
            if !raw_model[used..].trim().is_empty() {
                continue;
            }
            if line[s1..e1].trim().parse::<i32>().ok() != Some(4) {
                continue;
            }
            let Ok(value) = parse_script_literal(&line[s2..e2]) else {
                continue;
            };
            let b = parse_model_value(&value).unwrap_or(false);
            models.insert(name.clone(), Value::Bool(b));
            entries.push(ScriptEntry {
                kind: ScriptEntryKind::ModelSelect(name),
                line_idx,
                value_start: s2,
                value_end: e2,
                value,
            });
        }
    }
    let mut root = Map::new();
    root.insert("globals".into(), Value::Object(globals));
    root.insert("selectable_models".into(), Value::Object(models));
    Ok(ScriptDoc {
        lines,
        entries,
        root: Value::Object(root),
        newline,
        indent,
    })
}

fn sync_script(doc: &mut ScriptDoc, new_root: &Value) -> Result<(), String> {
    let new_map = new_root
        .as_object()
        .ok_or_else(|| "OpenBOR script root must be an object".to_string())?;
    let new_globals = new_map
        .get("globals")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let new_models = new_map
        .get("selectable_models")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let old_root = doc.root.clone();
    let old_globals = old_root
        .get("globals")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let old_models = old_root
        .get("selectable_models")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    // Update existing lines.
    let mut modified: Vec<(usize, usize, usize, String)> = Vec::new();
    for entry in &doc.entries {
        let (key, value_opt) = match &entry.kind {
            ScriptEntryKind::NamedGlobal(name) => (name.clone(), new_globals.get(name)),
            ScriptEntryKind::IndexedGlobal(i) => {
                let key = format!("[{i}]");
                (key.clone(), new_globals.get(&key))
            }
            ScriptEntryKind::ModelSelect(name) => (name.clone(), new_models.get(name)),
        };
        let Some(new_val) = value_opt else {
            continue;
        };
        let changed = match &entry.kind {
            ScriptEntryKind::ModelSelect(_) => {
                parse_model_value(new_val)? != parse_model_value(&entry.value).unwrap_or(false)
            }
            _ => new_val != &entry.value,
        };
        if !changed {
            continue;
        }
        let replacement = match &entry.kind {
            ScriptEntryKind::ModelSelect(_) => {
                if parse_model_value(new_val)? { "1" } else { "0" }.to_string()
            }
            _ => format_script_literal(new_val)?,
        };
        modified.push((entry.line_idx, entry.value_start, entry.value_end, replacement));
        let _ = key;
    }
    // Apply replacements from right-to-left on each line (only one per line normally).
    modified.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    for (line_idx, start, end, repl) in modified {
        let line = doc.lines.get_mut(line_idx).unwrap();
        if line.is_char_boundary(start) && line.is_char_boundary(end) {
            line.replace_range(start..end, &repl);
        } else {
            return Err("internal OpenBOR script span error".into());
        }
    }

    // Append new globals/models before the closing brace.
    let mut new_lines: Vec<String> = Vec::new();
    for (key, val) in &new_globals {
        if old_globals.contains_key(key) || val.is_null() {
            continue;
        }
        let literal = format_script_literal(val)?;
        let call = if key.starts_with('[') && key.ends_with(']') {
            let idx = key[1..key.len() - 1]
                .parse::<i64>()
                .map_err(|_| format!("invalid indexed OpenBOR global {key:?}"))?;
            format!("{indent}setglobalvar({idx},{literal});{newline}", indent = doc.indent, newline = doc.newline)
        } else {
            format!(
                "{indent}setglobalvar({literal_key},{literal});{newline}",
                indent = doc.indent,
                literal_key = escape_openbor_string(key),
                newline = doc.newline
            )
        };
        new_lines.push(call);
    }
    for (name, val) in &new_models {
        if old_models.contains_key(name) {
            continue;
        }
        let b = parse_model_value(val)?;
        new_lines.push(format!(
            "{indent}changemodelproperty({name},{prop},{b});{newline}",
            indent = doc.indent,
            name = escape_openbor_string(name),
            prop = 4,
            b = if b { 1 } else { 0 },
            newline = doc.newline
        ));
    }
    if !new_lines.is_empty() {
        let close_idx = doc
            .lines
            .iter()
            .rposition(|l| l.trim() == "}")
            .ok_or_else(|| "OpenBOR script save has no closing brace".to_string())?;
        for (offset, line) in new_lines.into_iter().enumerate() {
            doc.lines.insert(close_idx + offset, line);
        }
    }
    Ok(())
}

// ── Public load/serialize ──────────────────────────────────────────────────

pub fn load_save(bytes: &[u8], kind: OpenBorKind) -> Result<LoadedSave, String> {
    let root = match kind {
        OpenBorKind::LevelSelect => levels_to_json(bytes)?,
        OpenBorKind::HighScore => highscore_to_json(bytes)?,
        OpenBorKind::Config => config_to_json(bytes)?,
        OpenBorKind::Script => parse_script_doc(bytes)?.root,
    };
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::OpenBor(OpenBorSaveMeta {
            kind,
            original_bytes: bytes.to_vec(),
        }),
    })
}

pub fn serialize(meta: &OpenBorSaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let kind = meta.kind;
    let original_root = match kind {
        OpenBorKind::LevelSelect => levels_to_json(&meta.original_bytes)?,
        OpenBorKind::HighScore => highscore_to_json(&meta.original_bytes)?,
        OpenBorKind::Config => config_to_json(&meta.original_bytes)?,
        OpenBorKind::Script => parse_script_doc(&meta.original_bytes)?.root,
    };
    if &original_root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    match kind {
        OpenBorKind::LevelSelect => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR save root must be an object".to_string())?;
            let count = out.len() / SAVELEVEL_SIZE;
            for (key, val) in map {
                let Some(idx_str) = key.strip_prefix("record_") else {
                    return Err(format!("unsupported OpenBOR save record {key:?}"));
                };
                let idx: usize = idx_str
                    .parse()
                    .map_err(|_| format!("invalid OpenBOR record name {key:?}"))?;
                if idx >= count {
                    return Err("OpenBOR save cannot add new difficulty records here".into());
                }
                let rec = &mut out[idx * SAVELEVEL_SIZE..(idx + 1) * SAVELEVEL_SIZE];
                let obj = val
                    .as_object()
                    .ok_or_else(|| "OpenBOR record must be an object".to_string())?;
                sync_level_record(rec, obj)?;
            }
            if !looks_like_levels(&out) {
                return Err("edited OpenBOR save failed format validation".into());
            }
            Ok(out)
        }
        OpenBorKind::HighScore => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR high-score root must be an object".to_string())?;
            sync_highscore(&mut out, map)?;
            if !looks_like_highscore(&out) {
                return Err("edited OpenBOR high-score file failed validation".into());
            }
            Ok(out)
        }
        OpenBorKind::Config => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR config root must be an object".to_string())?;
            sync_config(&mut out, map)?;
            if !looks_like_config(&out) {
                return Err("edited OpenBOR config file failed validation".into());
            }
            Ok(out)
        }
        OpenBorKind::Script => {
            let mut doc = parse_script_doc(&meta.original_bytes)?;
            sync_script(&mut doc, new_root)?;
            let out = doc.lines.concat().into_bytes();
            if !looks_like_script(&out) {
                return Err("edited OpenBOR script save failed validation".into());
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openbor_level_save_synthetic_roundtrip_and_edit() {
        let mut buf = vec![0u8; SAVELEVEL_SIZE];
        write_fixed_string(&mut buf, SL_DNAME, 50, "TEST_SET", "dName").unwrap();
        wr_u32(&mut buf, SL_LEVEL, 12);
        wr_u32(&mut buf, SL_STAGE, 3);
        wr_u32(&mut buf, SL_PLIVES, 2);
        wr_u32(&mut buf, SL_PSCORES, 5000);
        wr_i32(&mut buf, SL_FLAG, 1);
        write_fixed_string(&mut buf, SL_PNAME, 50, "Hero", "pName").unwrap();
        write_fixed_string(&mut buf, SL_SKIPSELECT, 512, "skipselect Hero", "skip").unwrap();
        // Preserve junk after the NUL terminator.
        buf[SL_SKIPSELECT + 15] = b'!';
        assert_eq!(detect(&buf), Some(OpenBorKind::LevelSelect));
        let loaded = load_save(&buf, OpenBorKind::LevelSelect).unwrap();
        assert_eq!(loaded.root["record_0"]["dName"], "TEST_SET");
        assert_eq!(loaded.root["record_0"]["level"], 12);
        assert_eq!(loaded.root["record_0"]["pScores"][0], 5000);
        assert_eq!(loaded.root["record_0"]["pName"][0], "Hero");
        let same = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::LevelSelect,
                original_bytes: buf.clone(),
            },
            &loaded.root,
        )
        .unwrap();
        assert_eq!(same, buf);

        let mut edited = loaded.root.clone();
        edited["record_0"]["pScores"][0] = Value::from(7777);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::LevelSelect,
                original_bytes: buf.clone(),
            },
            &edited,
        )
        .unwrap();
        assert_eq!(rd_u32(&out, SL_PSCORES), 7777);
        assert_eq!(out[SL_SKIPSELECT + 15], b'!');
        let mut expected = buf.clone();
        wr_u32(&mut expected, SL_PSCORES, 7777);
        assert_eq!(out, expected);
    }

    #[test]
    fn openbor_highscore_and_config_edits() {
        let mut hi = vec![0u8; HIGHSCORE_SIZE];
        wr_u32(&mut hi, 0, CV_HIGH_SCORE);
        wr_u32(&mut hi, 4, 1234);
        write_fixed_string(&mut hi, 44, 50, "ACE", "name").unwrap();
        assert_eq!(detect(&hi), Some(OpenBorKind::HighScore));
        let loaded = load_save(&hi, OpenBorKind::HighScore).unwrap();
        assert_eq!(loaded.root["highsc"][0], 1234);
        assert_eq!(loaded.root["hscoren"][0], "ACE");
        let mut root = loaded.root.clone();
        root["highsc"][1] = Value::from(999);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::HighScore,
                original_bytes: hi,
            },
            &root,
        )
        .unwrap();
        assert_eq!(rd_u32(&out, 8), 999);

        let mut cfg = vec![0u8; CONFIG_SIZE];
        wr_u32(&mut cfg, 0, CONFIG_COMPATIBLE_VERSION);
        wr_i32(&mut cfg, 12, 100);
        wr_f32(&mut cfg, 316, 1.5);
        assert_eq!(detect(&cfg), Some(OpenBorKind::Config));
        let loaded = load_save(&cfg, OpenBorKind::Config).unwrap();
        assert_eq!(loaded.root["soundvol"], 100);
        assert_eq!(loaded.root["hwscale"], 1.5);
        let mut root = loaded.root.clone();
        root["soundvol"] = Value::from(55);
        root["hwscale"] = Value::from(2.0);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Config,
                original_bytes: cfg,
            },
            &root,
        )
        .unwrap();
        assert_eq!(rd_i32(&out, 12), 55);
        assert_eq!(rd_f32(&out, 316), 2.0);
    }

    #[test]
    fn openbor_script_preserves_lines_and_updates_values() {
        let text = "void main() {\n\tsetglobalvar(\"a\",1);\n\tsetglobalvar(\"s\",\"hello\");\n\tsetglobalvar(\"f\",130.000000);\n\tsetglobalvar(27,0);\n\tchangemodelproperty(\"Hero\",4,1);\n}\n";
        let bytes = text.as_bytes();
        assert_eq!(detect(bytes), Some(OpenBorKind::Script));
        let loaded = load_save(bytes, OpenBorKind::Script).unwrap();
        assert_eq!(loaded.root["globals"]["a"], 1);
        assert_eq!(loaded.root["globals"]["s"], "hello");
        assert_eq!(loaded.root["globals"]["f"], 130.0);
        assert_eq!(loaded.root["globals"]["[27]"], 0);
        assert_eq!(loaded.root["selectable_models"]["Hero"], true);
        let same = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Script,
                original_bytes: bytes.to_vec(),
            },
            &loaded.root,
        )
        .unwrap();
        assert_eq!(same, bytes);

        let mut root = loaded.root.clone();
        root["globals"]["a"] = Value::from(9);
        root["globals"]["s"] = Value::String("x\n\"y\"".into());
        root["globals"]["f"] = Value::from(2.5);
        root["globals"]["[27]"] = Value::from(4);
        root["globals"]["newG"] = Value::from(77);
        root["selectable_models"]["Hero"] = Value::Bool(false);
        root["selectable_models"]["NewModel"] = Value::Bool(true);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Script,
                original_bytes: bytes.to_vec(),
            },
            &root,
        )
        .unwrap();
        let out_text = String::from_utf8(out.clone()).unwrap();
        assert!(out_text.contains("\tsetglobalvar(\"a\",9);\n"));
        assert!(out_text.contains("\tsetglobalvar(\"s\",\"x\\n\\\"y\\\"\");\n"));
        assert!(out_text.contains("\tsetglobalvar(\"f\",2.500000);\n"));
        assert!(out_text.contains("\tsetglobalvar(27,4);\n"));
        assert!(out_text.contains("\tchangemodelproperty(\"Hero\",4,0);\n"));
        assert!(out_text.contains("\tsetglobalvar(\"newG\",77);\n"));
        assert!(out_text.contains("\tchangemodelproperty(\"NewModel\",4,1);\n"));
        let back = load_save(&out, OpenBorKind::Script).unwrap();
        assert_eq!(back.root, root);
        // Unchanged line for existing float literally kept its 6-decimal text.
        assert!(out_text.contains("setglobalvar(\"f\",2.500000);"));
    }
}
