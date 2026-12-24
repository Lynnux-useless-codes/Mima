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

