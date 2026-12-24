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

