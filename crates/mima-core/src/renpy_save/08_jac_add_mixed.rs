fn jac_add_mixed(
    pt: &JacPoint,
    qx: &BigUint,
    qy: &BigUint,
    p: &BigUint,
    a: &BigUint,
) -> JacPoint {
    if pt.z.is_zero() {
        return JacPoint {
            x: qx.clone(),
            y: qy.clone(),
            z: BigUint::one(),
        };
    }
    let z2 = mod_sq(&pt.z, p);
    let z3 = mod_mul(&z2, &pt.z, p);
    let u2 = mod_mul(qx, &z2, p);
    let s2 = mod_mul(qy, &z3, p);
    let h = mod_sub(&u2, &pt.x, p);
    let r = mod_sub(&s2, &pt.y, p);
    if h.is_zero() {
        if r.is_zero() {
            return jac_double(pt, p, a);
        }
        return JacPoint::inf();
    }
    let two = BigUint::from(2u32);
    let h2 = mod_sq(&h, p);
    let h3 = mod_mul(&h2, &h, p);
    let xh2 = mod_mul(&pt.x, &h2, p);
    let two_xh2 = mod_mul(&two, &xh2, p);
    let x3 = mod_sub(&mod_sub(&mod_sq(&r, p), &h3, p), &two_xh2, p);
    let y3 = mod_sub(
        &mod_mul(&r, &mod_sub(&xh2, &x3, p), p),
        &mod_mul(&pt.y, &h3, p),
        p,
    );
    let z3 = mod_mul(&pt.z, &h, p);
    JacPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

fn p256_scalar_mul_g(k: &BigUint) -> Result<(BigUint, BigUint), String> {
    let p = p256_p();
    let n = p256_n();
    let _ = n;
    let a = &p - BigUint::from(3u32);
    let gx = p256_gx();
    let gy = p256_gy();
    let mut r = JacPoint::inf();
    for byte in k.to_bytes_be() {
        for bit in (0..8).rev() {
            r = jac_double(&r, &p, &a);
            if (byte >> bit) & 1 == 1 {
                r = jac_add_mixed(&r, &gx, &gy, &p, &a);
            }
        }
    }
    if r.z.is_zero() {
        return Err("P-256 point at infinity".into());
    }
    let z_inv = r.z.modpow(&(&p - BigUint::from(2u32)), &p);
    let z_inv2 = mod_sq(&z_inv, &p);
    let x = mod_mul(&r.x, &z_inv2, &p);
    let z_inv3 = mod_mul(&z_inv2, &z_inv, &p);
    let y = mod_mul(&r.y, &z_inv3, &p);
    Ok((x, y))
}

fn scalar_padded(v: &BigUint) -> [u8; 32] {
    let b = v.to_bytes_be();
    let mut out = [0u8; 32];
    let start = 32usize.saturating_sub(b.len());
    let take = b.len().min(32);
    out[start..start + take].copy_from_slice(&b[b.len() - take..]);
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x67452301,
        0xEFCDAB89,
        0x98BADCFE,
        0x10325476,
        0xC3D2E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn ecdsa_sign_sha1(
    data: &[u8],
    d: &BigUint,
    rng: &dyn ring::rand::SecureRandom,
) -> Result<[u8; 64], String> {
    let n = p256_n();
    let z = BigUint::from_bytes_be(&sha1(data));
    let z = if z >= n { z % &n } else { z };
    loop {
        let mut kb = [0u8; 32];
        rng.fill(&mut kb)
            .map_err(|_| "could not generate ECDSA nonce".to_string())?;
        let k = BigUint::from_bytes_be(&kb);
        if k.is_zero() || k >= n {
            continue;
        }
        let (rx, _) = p256_scalar_mul_g(&k)?;
        let r = &rx % &n;
        if r.is_zero() {
            continue;
        }
        let k_inv = k.modpow(&(&n - BigUint::from(2u32)), &n);
        let rd = (&r * d) % &n;
        let sum = (&z + rd) % &n;
        let s = (k_inv * sum) % &n;
        if s.is_zero() {
            continue;
        }
        let r32 = scalar_padded(&r);
        let s32 = scalar_padded(&s);
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&r32);
        sig[32..].copy_from_slice(&s32);
        return Ok(sig);
    }
}

