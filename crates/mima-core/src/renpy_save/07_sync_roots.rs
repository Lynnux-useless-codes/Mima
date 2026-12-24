fn sync_roots(top: &mut RValue, new_root: &Value) -> Result<(), String> {
    let RValue::Tuple(t) = top else {
        return Err("Ren'Py save log is not a (roots, log) tuple".into());
    };
    let Some(RValue::Dict(roots_rc)) = t.first() else {
        return Err("Ren'Py save roots are not a dict".into());
    };
    let roots_rc = roots_rc.clone();
    let map = new_root
        .as_object()
        .ok_or_else(|| "Ren'Py save root must be an object".to_string())?;
    for (key, new_val) in map {
        let mut found = false;
        {
            let mut entries = roots_rc.borrow_mut();
            for (k, v) in entries.iter_mut() {
                if rvalue_key_string(k).as_deref() == Some(key.as_str()) {
                    if !new_val.is_null() {
                        sync_value(v, new_val)?;
                    }
                    found = true;
                    break;
                }
            }
        }
        if !found && !new_val.is_null() {
            roots_rc.borrow_mut().push((
                RValue::Str(Rc::from(key.as_str())),
                json_to_rvalue(new_val)?,
            ));
        }
    }
    Ok(())
}

// ──────────────────────────────────────────────────────────────────────────
// Ren'Py save signatures (ECDSA P-256 / SHA-1, raw r||s)
// ──────────────────────────────────────────────────────────────────────────

fn signing_keys_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(root) = std::env::var_os("RENPY_PATH_TO_SAVES") {
        out.push(PathBuf::from(root).join("tokens").join("security_keys.txt"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        out.push(home.join(".renpy/tokens/security_keys.txt"));
        out.push(home.join("Library/RenPy/tokens/security_keys.txt"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(
            PathBuf::from(appdata)
                .join("RenPy")
                .join("tokens")
                .join("security_keys.txt"),
        );
    }
    out
}

struct SigningKey {
    scalar: BigUint,
    verifying_b64: String,
}

fn load_signing_keys() -> Result<Vec<SigningKey>, String> {
    let Some(path) = signing_keys_candidates()
        .into_iter()
        .find(|p| p.is_file())
    else {
        return Ok(Vec::new());
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let mut keys = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("signing-key") || parts.len() < 2 {
            continue;
        }
        let priv_der = base64::engine::general_purpose::STANDARD
            .decode(parts[1])
            .map_err(|_| "invalid Ren'Py signing key base64".to_string())?;
        let scalar = parse_sec1_private_scalar(&priv_der)?;
        let verifying_der = if parts.len() >= 3 {
            base64::engine::general_purpose::STANDARD
                .decode(parts[2])
                .map_err(|_| "invalid Ren'Py verifying key base64".to_string())?
        } else {
            let point = public_point_from_sec1(&priv_der, &scalar, true);
            spki_from_point(&point)
        };
        keys.push(SigningKey {
            scalar,
            verifying_b64: base64::engine::general_purpose::STANDARD
                .encode(&verifying_der),
        });
    }
    Ok(keys)
}

fn sign_load_data(log: &[u8]) -> Result<Option<String>, String> {
    let keys = load_signing_keys()?;
    if keys.is_empty() {
        return Ok(None);
    }
    let rng = ring::rand::SystemRandom::new();
    let mut out = String::new();
    for key in &keys {
        let sig = ecdsa_sign_sha1(log, &key.scalar, &rng)?;
        out.push_str("signature ");
        out.push_str(&key.verifying_b64);
        out.push(' ');
        out.push_str(&base64::engine::general_purpose::STANDARD.encode(sig));
        out.push('\n');
    }
    Ok(Some(out))
}

fn der_tlv<'a>(data: &'a [u8], pos: &mut usize) -> Result<(u8, &'a [u8]), String> {
    if *pos >= data.len() {
        return Err("truncated DER".into());
    }
    let tag = data[*pos];
    *pos += 1;
    if *pos >= data.len() {
        return Err("truncated DER length".into());
    }
    let lb = data[*pos];
    *pos += 1;
    let len = if lb & 0x80 == 0 {
        lb as usize
    } else {
        let n = (lb & 0x7f) as usize;
        if n == 0 || n > 8 || *pos + n > data.len() {
            return Err("bad DER length".into());
        }
        let mut len = 0usize;
        for _ in 0..n {
            len = (len << 8) | data[*pos] as usize;
            *pos += 1;
        }
        len
    };
    if *pos + len > data.len() {
        return Err("truncated DER value".into());
    }
    let value = &data[*pos..*pos + len];
    *pos += len;
    Ok((tag, value))
}

fn parse_sec1_private_scalar(der: &[u8]) -> Result<BigUint, String> {
    let mut pos = 0;
    let (tag, seq) = der_tlv(der, &mut pos)?;
    if tag != 0x30 {
        return Err("Ren'Py signing key is not a DER sequence".into());
    }
    let mut i = 0;
    let (t_ver, _ver) = der_tlv(seq, &mut i)?;
    if t_ver != 0x02 {
        return Err("Ren'Py signing key missing version".into());
    }
    let (t_key, key_bytes) = der_tlv(seq, &mut i)?;
    if t_key != 0x04 || key_bytes.is_empty() || key_bytes.len() > 33 {
        return Err("Ren'Py signing key missing private scalar".into());
    }
    let key_bytes = if key_bytes.len() == 33 && key_bytes[0] == 0 {
        &key_bytes[1..]
    } else {
        key_bytes
    };
    let scalar = BigUint::from_bytes_be(key_bytes);
    let n = p256_n();
    if scalar.is_zero() || scalar >= n {
        return Err("invalid P-256 private scalar".into());
    }
    Ok(scalar)
}

fn public_point_from_sec1(der: &[u8], scalar: &BigUint, allow_derive: bool) -> Vec<u8> {
    let mut pos = 0;
    if let Ok((0x30, seq)) = der_tlv(der, &mut pos) {
        let mut i = 0;
        let mut _version = None;
        let mut _private = None;
        while i < seq.len() {
            let Ok((tag, value)) = der_tlv(seq, &mut i) else {
                break;
            };
            match tag {
                0x02 => _version = Some(value),
                0x04 => _private = Some(value),
                0xa1 => {
                    let mut j = 0;
                    if let Ok((0x03, bits)) = der_tlv(value, &mut j) {
                        if bits.len() == 66 && bits[0] == 0 {
                            return bits[1..].to_vec();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if allow_derive {
        if let Ok((x, y)) = p256_scalar_mul_g(scalar) {
            let mut point = Vec::with_capacity(65);
            point.push(4);
            point.extend_from_slice(&scalar_padded(&x)[..]);
            point.extend_from_slice(&scalar_padded(&y)[..]);
            return point;
        }
    }
    Vec::new()
}

fn spki_from_point(point: &[u8]) -> Vec<u8> {
    let mut out = vec![
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
        0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    if point.len() == 65 {
        out.extend_from_slice(point);
    }
    out
}

fn p256_p() -> BigUint {
    BigUint::parse_bytes(
        b"ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
        16,
    )
    .unwrap()
}
fn p256_n() -> BigUint {
    BigUint::parse_bytes(
        b"ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
        16,
    )
    .unwrap()
}
fn p256_gx() -> BigUint {
    BigUint::parse_bytes(
        b"6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        16,
    )
    .unwrap()
}
fn p256_gy() -> BigUint {
    BigUint::parse_bytes(
        b"4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        16,
    )
    .unwrap()
}

fn mod_add(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    let s = a + b;
    if &s >= p {
        s - p
    } else {
        s
    }
}
fn mod_sub(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    if a >= b {
        a - b
    } else {
        p - (b - a)
    }
}
fn mod_mul(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    (a * b) % p
}
fn mod_sq(a: &BigUint, p: &BigUint) -> BigUint {
    (a * a) % p
}

#[derive(Clone)]
struct JacPoint {
    x: BigUint,
    y: BigUint,
    z: BigUint,
}
impl JacPoint {
    fn inf() -> Self {
        Self {
            x: BigUint::zero(),
            y: BigUint::zero(),
            z: BigUint::zero(),
        }
    }
}

fn jac_double(pt: &JacPoint, p: &BigUint, a: &BigUint) -> JacPoint {
    if pt.z.is_zero() || pt.y.is_zero() {
        return JacPoint::inf();
    }
    let two = BigUint::from(2u32);
    let three = BigUint::from(3u32);
    let four = BigUint::from(4u32);
    let eight = BigUint::from(8u32);
    let y2 = mod_sq(&pt.y, p);
    let s = mod_mul(&four, &mod_mul(&pt.x, &y2, p), p);
    let x2 = mod_sq(&pt.x, p);
    let z2 = mod_sq(&pt.z, p);
    let z4 = mod_sq(&z2, p);
    let m = mod_add(&mod_mul(&three, &x2, p), &mod_mul(a, &z4, p), p);
    let two_s = mod_mul(&two, &s, p);
    let x3 = mod_sub(&mod_sq(&m, p), &two_s, p);
    let y4 = mod_sq(&y2, p);
    let eight_y4 = mod_mul(&eight, &y4, p);
    let y3 = mod_sub(
        &mod_mul(&m, &mod_sub(&s, &x3, p), p),
        &eight_y4,
        p,
    );
    let z3 = mod_mul(&mod_mul(&two, &pt.y, p), &pt.z, p);
    JacPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

