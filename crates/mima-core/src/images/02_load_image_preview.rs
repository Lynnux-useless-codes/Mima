/// Prepare a displayable copy of `rel_path` under the temp preview cache.
pub fn load_image_preview(root: &Path, rel_path: &str) -> Result<ImagePreviewInfo> {
    let (bytes, mtime, src_size) = read_image_source(root, rel_path)?;

    let (data, encrypted, ext, format, width, height) = if is_tlg_bytes(&bytes) {
        let (png, width, height) = decode_tlg_to_png(&bytes)
            .with_context(|| format!("failed to decode TLG image {rel_path}"))?;
        (png, false, "png", "TLG", Some(width), Some(height))
    } else {
        let (data, encrypted) = if bytes.len() >= RPGMV_HEADER.len()
            && bytes[..RPGMV_HEADER.len()] == RPGMV_HEADER
        {
            let key = encryption_key(root).ok_or_else(|| {
                anyhow!(
                    "{} is encrypted but System.json has no valid encryptionKey",
                    rel_path
                )
            })?;
            let decrypted = decrypt_rpgmv(&bytes, &key)
                .ok_or_else(|| anyhow!("{}: failed to decrypt image", rel_path))?;
            (decrypted, true)
        } else {
            (bytes, false)
        };
        let Some((ext, format)) = detect_image_format(&data) else {
            return Err(anyhow!("{} is not a recognised image format", rel_path));
        };
        let (width, height) = if format == "PNG" {
            png_dimensions(&data)
        } else if format == "JPEG" {
            jpeg_dimensions(&data)
        } else {
            (None, None)
        };
        (data, encrypted, ext, format, width, height)
    };

    let mtime = mtime
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in [
        root.to_string_lossy().as_ref(),
        "\0",
        rel_path,
        "\0",
        &mtime.to_string(),
        "\0",
        &src_size.to_string(),
    ] {
        for b in part.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    let cache_dir = std::env::temp_dir().join("mima-image-previews");
    std::fs::create_dir_all(&cache_dir)?;
    let cache_path = cache_dir.join(format!("{hash:016x}.{ext}"));
    let needs_write = std::fs::metadata(&cache_path)
        .map(|m| m.len() != data.len() as u64)
        .unwrap_or(true);
    if needs_write {
        std::fs::write(&cache_path, &data)
            .with_context(|| format!("failed to write preview {}", cache_path.display()))?;
    }

    Ok(ImagePreviewInfo {
        cache_path,
        width,
        height,
        encrypted,
        size: src_size,
        format: format.to_string(),
    })
}

/// Directory where Mima exports decrypted/plain images for a game:
/// `<game root>/extract` next to the executable. RPG Maker MV projects whose
/// loaded root is `www` are mapped back up to the folder that holds the exe.
pub fn export_root_for_game(game_root: &Path) -> PathBuf {
    let mut base = game_root;
    if let Some(name) = base.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower == "www" {
            if let Some(parent) = base.parent() {
                base = parent;
            }
        } else if lower == "game" {
            if let Some(parent) = base.parent() {
                let has_launcher = parent.join("Game.exe").is_file()
                    || parent.join("nw.exe").is_file()
                    || parent.join("package.json").is_file();
                if has_launcher {
                    base = parent;
                }
            }
        }
    }
    base.join("extract")
}

fn image_export_rel_path(rel_path: &str, ext: &str) -> Result<PathBuf> {
    let normalized = rel_path.replace('\\', "/");
    let mut components: Vec<&str> = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(anyhow!("unsafe image path for export: {rel_path}"));
        }
        components.push(part);
    }
    let Some(last) = components.pop() else {
        return Err(anyhow!("empty image path for export"));
    };
    let stem = last.rsplit_once('.').map(|(s, _)| s).unwrap_or(last);
    if stem.is_empty() || stem == "." || stem == ".." {
        return Err(anyhow!("invalid image filename for export: {last}"));
    }
    let filename = format!("{stem}.{ext}");
    let mut out = PathBuf::new();
    for part in components {
        out.push(part);
    }
    out.push(filename);
    Ok(out)
}

/// Decrypt/decode one image asset (including TLG, encrypted RPG Maker
/// `.png_`/`.rpgmvp`, and archive images) and write a normal image file under
/// `export_root`, preserving the relative `img/...` directory structure and
/// replacing the source extension with the detected real format extension.
pub fn export_image(
    game_root: &Path,
    rel_path: &str,
    export_root: &Path,
) -> Result<PathBuf> {
    let preview = load_image_preview(game_root, rel_path)?;
    let ext = preview
        .cache_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");
    let rel = image_export_rel_path(rel_path, ext)?;
    let dest = export_root.join(rel);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create export folder {}", parent.display()))?;
    }
    std::fs::copy(&preview.cache_path, &dest)
        .with_context(|| format!("failed to write exported image {}", dest.display()))?;
    Ok(dest)
}

/// Build a preview of exactly what the AI receives: the decoded image with
/// hidden/excluded regions replaced by the same flat gray used before OCR.
/// Returns the cached preview path.
pub fn ai_view_preview(
    root: &Path,
    rel_path: &str,
    exclude: &[ImageMaskRegion],
) -> Result<PathBuf> {
    let preview = load_image_preview(root, rel_path)?;
    if exclude.is_empty() {
        return Ok(preview.cache_path);
    }
    let mut img = image::open(&preview.cache_path)
        .with_context(|| format!("failed to decode preview {}", preview.cache_path.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    for mask in exclude {
        if mask.x1 <= mask.x0 || mask.y1 <= mask.y0 {
            continue;
        }
        let (x0, y0, x1, y1) = mask.pixel_rect(w, h);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                img.put_pixel(x, y, image::Rgba([96, 96, 96, 255]));
            }
        }
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let feed = |hash: &mut u64, bytes: &[u8]| {
        for b in bytes {
            *hash ^= *b as u64;
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(&mut hash, root.to_string_lossy().as_bytes());
    feed(&mut hash, rel_path.as_bytes());
    feed(&mut hash, preview.cache_path.to_string_lossy().as_bytes());
    for mask in exclude {
        for v in [mask.x0, mask.y0, mask.x1, mask.y1] {
            feed(&mut hash, &v.to_bits().to_le_bytes());
        }
    }
    let cache_dir = std::env::temp_dir().join("mima-image-previews");
    std::fs::create_dir_all(&cache_dir)?;
    let path = cache_dir.join(format!("ai-{hash:016x}.png"));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .context("failed to encode AI view preview")?;
    std::fs::write(&path, &bytes)?;
    Ok(path)
}

/// Decode a raw asset file: decrypt if it has the RPGMV header, otherwise
/// return the bytes unchanged.
pub(crate) fn decode_asset_bytes(root: &Path, raw: &[u8]) -> Result<Vec<u8>> {
    if raw.len() >= RPGMV_HEADER.len() && raw[..RPGMV_HEADER.len()] == RPGMV_HEADER {
        let key = encryption_key(root).ok_or_else(|| {
            anyhow!("encrypted image but System.json has no valid encryptionKey")
        })?;
        decrypt_rpgmv(raw, &key).ok_or_else(|| anyhow!("failed to decrypt image"))
    } else {
        Ok(raw.to_vec())
    }
}

/// Encrypt plain image bytes the same way RPG Maker expects.
pub(crate) fn encrypt_rpgmv(plain: &[u8], key: &[u8; 16]) -> Vec<u8> {
    let mut body = plain.to_vec();
    for (i, byte) in key.iter().enumerate() {
        if i < body.len() {
            body[i] ^= *byte;
        }
    }
    let mut out = RPGMV_HEADER.to_vec();
    out.extend_from_slice(&body);
    out
}

/// Encrypt plain image bytes using the game's key.
pub(crate) fn encrypt_asset_bytes(root: &Path, plain: &[u8]) -> Result<Vec<u8>> {
    let key = encryption_key(root)
        .ok_or_else(|| anyhow!("encrypted image but System.json has no valid encryptionKey"))?;
    Ok(encrypt_rpgmv(plain, &key))
}

/// Decrypt an RPG Maker MV/MZ encrypted image payload with the 16-byte key.
pub fn decrypt_rpgmv(data: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    if data.len() < RPGMV_HEADER.len() + 16 || data[..RPGMV_HEADER.len()] != RPGMV_HEADER {
        return None;
    }
    let mut out = data[RPGMV_HEADER.len()..].to_vec();
    for (i, byte) in key.iter().enumerate() {
        out[i] ^= *byte;
    }
    Some(out)
}

/// `Some(encrypted)` when `name` looks like a supported image file.
fn image_file_kind(name: &str) -> Option<bool> {
    const ENCRYPTED_SUFFIXES: &[&str] = &[
        ".png_", ".jpg_", ".jpeg_", ".webp_", ".bmp_", ".gif_", ".rpgmvp",
    ];
    const IMAGE_EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "webp", "bmp", "gif", "tga", "dds", "ico", "svg", "tlg",
    ];
    let lower = name.to_lowercase();
    if ENCRYPTED_SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return Some(true);
    }
    let (_, ext) = lower.rsplit_once('.')?;
    IMAGE_EXTENSIONS.contains(&ext).then_some(false)
}

/// Read the 16-byte `encryptionKey` from `data/System.json`.
pub(crate) fn encryption_key(root: &Path) -> Option<[u8; 16]> {
    for rel in ["data/System.json", "www/data/System.json"] {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(hex) = value.get("encryptionKey").and_then(|v| v.as_str()) else {
            continue;
        };
        if hex.len() < 32 {
            continue;
        }
        let mut key = [0u8; 16];
        let mut ok = true;
        for i in 0..16 {
            match u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16) {
                Ok(byte) => key[i] = byte,
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            return Some(key);
        }
    }
    None
}

fn detect_image_format(data: &[u8]) -> Option<(&'static str, &'static str)> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "PNG"))
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "JPEG"))
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some(("gif", "GIF"))
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(("webp", "WebP"))
    } else if data.starts_with(b"BM") {
        Some(("bmp", "BMP"))
    } else {
        None
    }
}

fn png_dimensions(data: &[u8]) -> (Option<u32>, Option<u32>) {
    if data.len() < 24 {
        return (None, None);
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    (Some(width), Some(height))
}

