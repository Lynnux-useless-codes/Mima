//! Easy Save 3 (`.es3`) save editing.
//!
//! Unity's Easy Save 3 plugin stores saves as compact JSON wrapped in an
//! optional GZip layer and an optional AES-128-CBC layer:
//!
//! ```text
//! file = IV[16] || AES-CBC(key, IV, PKCS7(plaintext))
//! key  = PBKDF2-HMAC-SHA1(password, salt = IV, 100 iterations, 16 bytes)
//! ```
//!
//! ES3 JSON wraps each top-level value in `{"__type": "...", "value": ...}` and
//! writes integer dictionary keys without quotes. Those bare keys are restored
//! when writing back so the game's ES3 reader keeps accepting the file.

use crate::savefile::{LoadedSave, SaveFormat, SaveStyle};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;
use std::io::{Read, Write};
use std::num::NonZeroU32;
use ring::rand::SecureRandom;

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

const SALT_LEN: usize = 16;
const PBKDF2_ITERATIONS: u32 = 100;

/// Common default Easy Save 3 passwords. Tried in order when a `.es3` file is
/// encrypted; the first one that produces valid ES3 JSON is retained for
/// re-encryption when saving.
const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "Password",
    "PASSWORD",
    "es3",
    "ES3",
    "ES3Save",
    "easy save",
    "EasySave",
    "easysave",
    "123456",
    "12345678",
    "123456789",
    "1234",
    "12345",
    "default",
    "Default",
    "secret",
    "key",
    "unity",
    "Unity",
    "player",
    "admin",
    "save",
    "game",
    "encrypt",
    "",
];

#[derive(Clone, PartialEq, Eq)]
pub struct Es3SaveMeta {
    pub original_bytes: Vec<u8>,
    pub encrypted: bool,
    pub compressed: bool,
    password: String,
    /// Object paths whose integer keys were written bare (unquoted) in the
    /// original ES3 JSON. Path segments are encoded as `/o:<hex key>` and
    /// `/i:<index>`.
    bare_key_objects: HashSet<String>,
}

impl fmt::Debug for Es3SaveMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Es3SaveMeta")
            .field("original_bytes", &self.original_bytes.len())
            .field("encrypted", &self.encrypted)
            .field("compressed", &self.compressed)
            .field("password", &"<redacted>")
            .field("bare_key_objects", &self.bare_key_objects.len())
            .finish()
    }
}

// ── Crypto / compression ───────────────────────────────────────────────────

fn derive_key(password: &str, salt: &[u8; SALT_LEN]) -> [u8; 16] {
    let mut key = [0u8; 16];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA1,
        NonZeroU32::new(PBKDF2_ITERATIONS).expect("nonzero iterations"),
        salt,
        password.as_bytes(),
        &mut key,
    );
    key
}

fn decrypt_es3(bytes: &[u8], password: &str) -> Option<Vec<u8>> {
    if bytes.len() < SALT_LEN + 16 || (bytes.len() - SALT_LEN) % 16 != 0 {
        return None;
    }
    let mut iv = [0u8; SALT_LEN];
    iv.copy_from_slice(&bytes[..SALT_LEN]);
    let key = derive_key(password, &iv);
    let mut buf = bytes[SALT_LEN..].to_vec();
    let plain = Aes128CbcDec::new(&key.into(), &iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .ok()?;
    Some(plain.to_vec())
}

fn encrypt_es3(plain: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let rng = ring::rand::SystemRandom::new();
    let mut iv = [0u8; SALT_LEN];
    rng.fill(&mut iv)
        .map_err(|_| "could not generate Easy Save 3 IV".to_string())?;
    let key = derive_key(password, &iv);
    let ct = Aes128CbcEnc::new(&key.into(), &iv.into())
        .encrypt_padded_vec_mut::<Pkcs7>(plain);
    let mut out = Vec::with_capacity(SALT_LEN + ct.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn gzip_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::GzBuilder::new()
        .write(Vec::new(), flate2::Compression::default());
    enc.write_all(data)
        .map_err(|e| format!("Easy Save 3 gzip failed: {e}"))?;
    enc.finish()
        .map_err(|e| format!("Easy Save 3 gzip failed: {e}"))
}

fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = flate2::read::GzDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|e| format!("Easy Save 3 gzip decompress failed: {e}"))?;
    Ok(out)
}

// ── ES3 JSON normalization / serialization ─────────────────────────────────

fn path_child_object(parent: &str, key: &str) -> String {
    let mut out = String::with_capacity(parent.len() + key.len() * 2 + 4);
    out.push_str(parent);
    out.push_str("/o:");
    for b in key.as_bytes() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn path_child_index(parent: &str, index: usize) -> String {
    format!("{parent}/i:{index}")
}

fn is_bare_int_key(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Wrap bare integer object keys like `123:[...]` in quotes so serde_json can
/// parse the document. Uses a unique sentinel prefix to remember which keys
/// were bare, then restores the literal keys while recording their object
/// paths for serialization.
fn normalize_and_parse(text: &str) -> Result<(Value, HashSet<String>), String> {
    let mut prefix = "__MIMA_ES3_BARE_KEY_".to_string();
    while text.contains(&prefix) {
        prefix.push('_');
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 64);
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            // Copy UTF-8 bytes through unchanged while tracking ASCII escapes.
            if b == b'"' && !escaped {
                in_string = false;
                out.push('"');
                i += 1;
                continue;
            }
            if b == b'\\' && !escaped {
                escaped = true;
                out.push('\\');
                i += 1;
                continue;
            }
            escaped = false;
            if b < 0x80 {
                out.push(b as char);
                i += 1;
            } else {
                let ch = text[i..]
                    .chars()
                    .next()
                    .ok_or_else(|| "invalid UTF-8 in Easy Save 3 save".to_string())?;
                out.push(ch);
                i += ch.len_utf8();
            }
            continue;
        }
        if b == b'"' {
            in_string = true;
            escaped = false;
            out.push('"');
            i += 1;
            continue;
        }
        // A bare integer key: optional '-', one or more digits, optional
        // whitespace, then ':'. Numbers in values are followed by ',', '}',
        // ']' or end-of-input instead.
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            let mut j = i;
            if bytes[j] == b'-' {
                j += 1;
            }
            let digits_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > digits_start {
                // A decimal/exponent number cannot be a bare integer key.
                let numeric_continuation = j < bytes.len()
                    && matches!(bytes[j], b'.' | b'e' | b'E');
                let mut k = j;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if !numeric_continuation && k < bytes.len() && bytes[k] == b':' {
                    let token = &text[start..j];
                    out.push('"');
                    out.push_str(&prefix);
                    out.push_str(token);
                    out.push('"');
                    i = j;
                    continue;
                }
            }
        }
        if b < 0x80 {
            out.push(b as char);
            i += 1;
        } else {
            let ch = text[i..]
                .chars()
                .next()
                .ok_or_else(|| "invalid UTF-8 in Easy Save 3 save".to_string())?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if in_string {
        return Err("unterminated string in Easy Save 3 save".into());
    }
    let parsed: Value = serde_json::from_str(&out)
        .map_err(|e| format!("not valid Easy Save 3 JSON: {e}"))?;
    let mut bare_objects = HashSet::new();
    let mut root = parsed;
    restore_numeric_keys(&mut root, &prefix, "", &mut bare_objects);
    Ok((root, bare_objects))
}

fn restore_numeric_keys(
    value: &mut Value,
    prefix: &str,
    path: &str,
    bare_objects: &mut HashSet<String>,
) {
    match value {
        Value::Object(map) => {
            let mut has_bare = false;
            let old = std::mem::take(map);
            for (key, mut child) in old {
                let real_key = if let Some(rest) = key.strip_prefix(prefix) {
                    if is_bare_int_key(rest) {
                        has_bare = true;
                        rest.to_string()
                    } else {
                        key
                    }
                } else {
                    key
                };
                let child_path = path_child_object(path, &real_key);
                restore_numeric_keys(&mut child, prefix, &child_path, bare_objects);
                map.insert(real_key, child);
            }
            if has_bare {
                bare_objects.insert(path.to_string());
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter_mut().enumerate() {
                let child_path = path_child_index(path, idx);
                restore_numeric_keys(item, prefix, &child_path, bare_objects);
            }
        }
        _ => {}
    }
}

fn push_es3_string(s: &str, out: &mut String) -> Result<(), String> {
    let quoted = serde_json::to_string(s).map_err(|e| e.to_string())?;
    // Easy Save 3's JSON writer escapes forward slashes (e.g. `Prefabs\/...`).
    if quoted.contains('/') {
        out.push_str(&quoted.replace('/', "\\/"));
    } else {
        out.push_str(&quoted);
    }
    Ok(())
}

fn write_es3_json(value: &Value, path: &str, meta: &Es3SaveMeta, out: &mut String) -> Result<(), String> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => push_es3_string(s, out)?,
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let child_path = path_child_index(path, idx);
                write_es3_json(item, &child_path, meta, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let bare_keys = meta.bare_key_objects.contains(path);
            for (idx, (key, child)) in map.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if bare_keys && is_bare_int_key(key) {
                    out.push_str(key);
                } else {
                    push_es3_string(key, out)?;
                }
                out.push(':');
                let child_path = path_child_object(path, key);
                write_es3_json(child, &child_path, meta, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn serialize_es3_json(root: &Value, meta: &Es3SaveMeta) -> Result<Vec<u8>, String> {
    let mut out = String::new();
    write_es3_json(root, "", meta, &mut out)?;
    Ok(out.into_bytes())
}

// ── Decoding / encoding files ──────────────────────────────────────────────

struct DecodedEs3 {
    root: Value,
    encrypted: bool,
    compressed: bool,
    password: String,
    bare_keys: HashSet<String>,
}

fn decode_file(bytes: &[u8]) -> Result<DecodedEs3, String> {
    // Plain (possibly BOM-prefixed) JSON.
    let plain_json = std::str::from_utf8(bytes).ok().map(|s| {
        let body = s.strip_prefix('\u{feff}').unwrap_or(s);
        body.trim_start().starts_with('{').then_some(body)
    });
    if let Some(Some(text)) = plain_json {
        let (root, bare_keys) = normalize_and_parse(text)?;
        return Ok(DecodedEs3 {
            root,
            encrypted: false,
            compressed: false,
            password: String::new(),
            bare_keys,
        });
    }

    // Plain GZip-compressed JSON (ES3 compression enabled without encryption).
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let raw = gzip_decompress(bytes)?;
        let text = String::from_utf8(raw)
            .map_err(|_| "Easy Save 3 gzip data is not UTF-8 JSON".to_string())?;
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let (root, bare_keys) = normalize_and_parse(body)?;
        return Ok(DecodedEs3 {
            root,
            encrypted: false,
            compressed: true,
            password: String::new(),
            bare_keys,
        });
    }

    // Encrypted ES3 (IV + AES-CBC). Try common Easy Save 3 passwords.
    let mut had_padding_match = false;
    for password in COMMON_PASSWORDS {
        let Some(plain) = decrypt_es3(bytes, password) else {
            continue;
        };
        had_padding_match = true;
        let (json_bytes, compressed) = if plain.starts_with(&[0x1f, 0x8b]) {
            match gzip_decompress(&plain) {
                Ok(v) => (v, true),
                Err(_) => continue,
            }
        } else {
            (plain, false)
        };
        let Ok(text) = std::str::from_utf8(&json_bytes) else {
            continue;
        };
        let body = text.strip_prefix('\u{feff}').unwrap_or(text);
        if !body.trim_start().starts_with('{') {
            continue;
        }
        match normalize_and_parse(body) {
            Ok((root, bare_keys)) => {
                return Ok(DecodedEs3 {
                    root,
                    encrypted: true,
                    compressed,
                    password: (*password).to_string(),
                    bare_keys,
                });
            }
            Err(_) => continue,
        }
    }
    if had_padding_match {
        Err("encrypted Easy Save 3 save: password not recognized (let Mima know the game's ES3 password if it is not a common default)".into())
    } else {
        Err("not a recognized Easy Save 3 save".into())
    }
}

/// True when bytes are a plaintext ES3 JSON document (used by content-based
/// detection when the caller has no `.es3` path hint).
pub fn looks_like_es3_bytes(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let body = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    if !body.starts_with('{') {
        return false;
    }
    body.contains("\":{\"__type\":") && body.contains("\"value\":")
}

/// Load and parse an Easy Save 3 file (plain, GZip-only, or AES-encrypted).
pub fn load_save(bytes: &[u8]) -> Result<LoadedSave, String> {
    let decoded = decode_file(bytes)?;
    let meta = Es3SaveMeta {
        original_bytes: bytes.to_vec(),
        encrypted: decoded.encrypted,
        compressed: decoded.compressed,
        password: decoded.password,
        bare_key_objects: decoded.bare_keys,
    };
    let format = SaveFormat::Es3(meta);
    let entries = crate::savefile::flatten_save_for_format(&decoded.root, &format);
    Ok(LoadedSave {
        root: decoded.root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format,
    })
}

/// Serialize edited ES3 data back into its original encryption/compression
/// envelope. Unchanged saves return the original bytes exactly.
pub fn serialize(meta: &Es3SaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let decoded = decode_file(&meta.original_bytes)?;
    if &decoded.root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    let json = serialize_es3_json(new_root, meta)?;
    let payload = if meta.compressed {
        gzip_compress(&json)?
    } else {
        json
    };
    if meta.encrypted {
        // Re-derive the password from the original load when possible; use the
        // password retained in metadata to match the original file.
        encrypt_es3(&payload, &meta.password)
    } else {
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::savefile::{SaveEdit, SaveKey};

    fn es3_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/dlsitegames/elenastory",
        )
    }

    fn sample_json() -> &'static str {
        r#"{"gold":{"__type":"int","value":0},"obj":{"__type":"Foo,Assembly-CSharp","value":{"name":"a\/b","flags":[true,false,true]}},"dict":{"__type":"System.Collections.Generic.Dictionary`2[[System.Int32, mscorlib]],mscorlib","value":{123:{"__type":"int","value":5},-7:{"__type":"bool","value":true}}}}"#
    }

    #[test]
    fn es3_plain_numeric_keys_roundtrip_and_edit() {
        let text = sample_json();
        let bytes = text.as_bytes();
        assert!(looks_like_es3_bytes(bytes));
        let loaded = load_save(bytes).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["obj"]["value"]["name"], "a/b");
        assert_eq!(loaded.root["dict"]["value"]["123"]["value"], 5);
        // __type metadata is hidden from editable entries.
        assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
        assert!(loaded.entries.iter().any(|e| e.display == "gold.value"));
        assert!(loaded.entries.iter().any(|e| e.display == "dict.value.-7.value"));

        let meta = match &loaded.format {
            SaveFormat::Es3(meta) => meta.clone(),
            _ => unreachable!(),
        };
        // Unchanged returns the exact original bytes.
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), bytes);
        // Edited output keeps bare integer keys and slash escaping.
        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(777);
        root["dict"]["value"]["123"]["value"] = Value::from(888);
        root["obj"]["value"]["flags"][1] = Value::Bool(true);
        let out = serialize(&meta, &root).unwrap();
        let out_text = String::from_utf8(out.clone()).unwrap();
        assert!(out_text.contains(r#""name":"a\/b""#), "{out_text}");
        assert!(out_text.contains("{123:"), "{out_text}");
        assert!(out_text.contains(",-7:"), "{out_text}");
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["gold"]["value"], 777);
        assert_eq!(back.root["dict"]["value"]["123"]["value"], 888);
        assert_eq!(back.root["obj"]["value"]["flags"][1], true);
    }

    #[test]
    fn es3_compressed_and_encrypted_roundtrip() {
        let text = sample_json().as_bytes();
        let gz = gzip_compress(text).unwrap();
        let loaded = load_save(&gz).unwrap();
        let meta = match &loaded.format {
            SaveFormat::Es3(m) => m.clone(),
            _ => unreachable!(),
        };
        assert!(meta.compressed && !meta.encrypted);
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), gz);
        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(42);
        let out = serialize(&meta, &root).unwrap();
        assert!(out.starts_with(&[0x1f, 0x8b]));
        assert_eq!(load_save(&out).unwrap().root["gold"]["value"], 42);

        let enc = encrypt_es3(&gz, "password").unwrap();
        assert_ne!(enc, gz);
        let loaded = load_save(&enc).unwrap();
        let meta = match &loaded.format {
            SaveFormat::Es3(m) => m.clone(),
            _ => unreachable!(),
        };
        assert!(meta.compressed && meta.encrypted);
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), enc);
        let mut root = loaded.root.clone();
        root["obj"]["value"]["name"] = Value::String("x/y".into());
        let out = serialize(&meta, &root).unwrap();
        assert_ne!(out, enc);
        assert_eq!(out.len() % 16, 0);
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["obj"]["value"]["name"], "x/y");
        // Wrong envelope data is rejected.
        let mut bad = enc.clone();
        bad[20] ^= 0x55;
        assert!(load_save(&bad).is_err());
    }

    #[test]
    fn es3_externally_encrypted_fixture_decrypts_and_edits() {
        let bytes = include_bytes!("../tests/fixtures/es3_sample.es3").to_vec();
        let loaded = load_save(&bytes).unwrap();
        let SaveFormat::Es3(meta) = &loaded.format else {
            panic!("expected ES3 format");
        };
        assert!(meta.encrypted && meta.compressed);
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["obj"]["value"]["name"], "a/b");
        assert_eq!(loaded.root["dict"]["value"]["-7"]["value"], true);
        assert_eq!(serialize(meta, &loaded.root).unwrap(), bytes);

        let mut root = loaded.root.clone();
        root["gold"]["value"] = Value::from(321);
        root["dict"]["value"]["123"]["value"] = Value::from(654);
        let out = serialize(meta, &root).unwrap();
        assert_ne!(out, bytes);
        let back = load_save(&out).unwrap();
        assert_eq!(back.root["gold"]["value"], 321);
        assert_eq!(back.root["dict"]["value"]["123"]["value"], 654);
        let text = String::from_utf8(gzip_decompress(&decrypt_es3(&out, "password").unwrap()).unwrap()).unwrap();
        assert!(text.contains("{123:"));
        assert!(text.contains(",-7:"));
        assert!(text.contains(r#""name":"a\/b""#));
    }

    #[test]
    fn real_elenas_story_es3_load_edit_and_roundtrip() {
        let path = es3_dir().join("SaveFile.es3");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        let SaveFormat::Es3(meta) = &loaded.format else {
            panic!("expected ES3 format");
        };
        assert!(meta.encrypted && meta.compressed);
        assert_eq!(loaded.root["gold"]["value"], 0);
        assert_eq!(loaded.root["exp"]["value"], 0);
        assert_eq!(loaded.root["PCLastMapKey"]["value"], 104);
        assert!(loaded.entries.iter().any(|e| e.display == "gold.value"));
        assert!(loaded.entries.iter().any(|e| e.display == "PCLastPositionKey.value.x"));
        assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
        assert_eq!(
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap(),
            original
        );

        let mut edited = loaded.root.clone();
        edited["gold"]["value"] = Value::from(12345);
        edited["exp"]["value"] = Value::from(678);
        edited["PCLastPositionKey"]["value"]["x"] = Value::from(111);
        edited["isQuest2End"]["value"] = Value::Bool(true);
        // A numeric dictionary entry under defaultDialgues2.
        edited["defaultDialgues2"]["value"]["110001"][2] = Value::Bool(true);
        let bytes = crate::savefile::serialize_loaded_save(&edited, &loaded.style, &loaded.format)
            .unwrap();
        assert_ne!(bytes, original);
        let back = load_save(&bytes).unwrap();
        assert_eq!(back.root["gold"]["value"], 12345);
        assert_eq!(back.root["exp"]["value"], 678);
        assert_eq!(back.root["PCLastPositionKey"]["value"]["x"], 111);
        assert_eq!(back.root["isQuest2End"]["value"], true);
        assert_eq!(back.root["defaultDialgues2"]["value"]["110001"][2], true);
        assert_eq!(back.root["SteamQuestData"]["value"]["currentIndex"], 0);

        // File API writes a .bak and reloads with edits intact.
        let dir = std::env::temp_dir().join(format!("mima-es3-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("SaveFile.es3");
        std::fs::write(&target, &original).unwrap();
        crate::savefile::write_loaded_save_file(
            &target,
            &edited,
            &loaded.style,
            &loaded.format,
        )
        .unwrap();
        assert_eq!(std::fs::read(dir.join("SaveFile.es3.bak")).unwrap(), original);
        let reloaded = crate::savefile::load_save_path(&target).unwrap();
        assert_eq!(reloaded.root["gold"]["value"], 12345);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_elenas_story_second_save_roundtrips() {
        let path = es3_dir().join("SaveFile_1.es3");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap(),
            original
        );
    }

    #[test]
    fn real_ntrhouse_txt_es3_files_load_and_roundtrip() {
        let dir = std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/KeganiLab/NtrHouse/Save",
        );
        let Ok(rd) = std::fs::read_dir(&dir) else { return; };
        let mut seen = 0;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let loaded = crate::savefile::load_save_path(&path)
                .unwrap_or_else(|e| panic!("{:?}: {e}", path));
            assert!(matches!(loaded.format, SaveFormat::Es3(_)), "{:?}", path);
            assert!(!loaded.entries.is_empty(), "{:?}", path);
            assert!(!loaded.entries.iter().any(|e| e.display.contains("__type")));
            let out = crate::savefile::serialize_loaded_save(
                &loaded.root,
                &loaded.style,
                &loaded.format,
            )
            .unwrap();
            assert_eq!(out, bytes, "unedited roundtrip {:?}", path);
            if path.file_name().and_then(|n| n.to_str()) == Some("Save1.txt") {
                assert_eq!(loaded.root["MainProgress"]["value"], 210);
                assert_eq!(loaded.root["CurrentGold"]["value"], 665);
                let mut edited = loaded.root.clone();
                edited["MainProgress"]["value"] = Value::from(999);
                edited["CurrentGold"]["value"] = Value::from(12345);
                let out = crate::savefile::serialize_loaded_save(
                    &edited,
                    &loaded.style,
                    &loaded.format,
                )
                .unwrap();
                let back = crate::savefile::load_save_bytes(&out);
                // load_save_bytes content detection works for ES3 JSON too.
                let back = back.unwrap();
                assert_eq!(back.root["MainProgress"]["value"], 999);
                assert_eq!(back.root["CurrentGold"]["value"], 12345);
            }
            seen += 1;
        }
        if seen > 0 {
            assert!(seen >= 5);
        }
    }

    #[test]
    fn es3_entries_support_apply_save_edits() {
        // Ensure the generic edit path works and doesn't alter wrapper metadata.
        let bytes = sample_json().as_bytes().to_vec();
        let mut loaded = load_save(&bytes).unwrap();
        let entry = loaded
            .entries
            .iter()
            .find(|e| e.display == "gold.value")
            .unwrap()
            .clone();
        crate::savefile::apply_save_edits(
            &mut loaded.root,
            &[(entry.path.clone(), SaveEdit::Int(55))],
        )
        .unwrap();
        assert_eq!(
            crate::savefile::save_entry_text(&loaded.root, &entry),
            "55"
        );
        let _ = SaveKey::Key("x".into());
        let out =
            crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                .unwrap();
        assert_eq!(load_save(&out).unwrap().root["gold"]["value"], 55);
    }
}
