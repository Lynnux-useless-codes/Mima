//! Image asset discovery and preview decoding for RPG Maker MV/MZ games.
//!
//! MV/MZ games can store images encrypted (`hasEncryptedImages`), where the
//! engine fetches `<name>.png_` and XOR-decrypts the first 16 bytes of the
//! body with `System.json`'s `encryptionKey`. The preview cache written here
//! is a normal PNG/JPEG/etc. under the OS temp folder, so the UI can display
//! it without touching the game files.

use anyhow::{anyhow, Context, Result};
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};
use tlg::{TlgReader, TlgType, TlgWriter};

/// Magic header prepended to RPG Maker MV/MZ encrypted assets.
pub(crate) const RPGMV_HEADER: [u8; 16] = [
    0x52, 0x50, 0x47, 0x4d, 0x56, 0x00, 0x00, 0x00, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// One image file found under the game's `img/` tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAsset {
    /// Path relative to the game root, using `/` separators (e.g.
    /// `img/pictures/foo.png_`).
    pub rel_path: String,
    pub size: u64,
    /// Whether the file is stored in RPG Maker's encrypted image format.
    pub encrypted: bool,
}

/// Result of preparing a preview for one image asset.
#[derive(Clone, Debug)]
pub struct ImagePreviewInfo {
    /// Path of the decrypted/plain image written to the temp cache.
    pub cache_path: PathBuf,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub encrypted: bool,
    /// Size of the source file on disk.
    pub size: u64,
    /// Human-readable format name (`PNG`, `JPEG`, …).
    pub format: String,
}

/// A rectangular area drawn on an image, normalized to 0..1000 relative to
/// the image width/height.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ImageMaskRegion {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

impl ImageMaskRegion {
    /// Convert the normalized box to pixels for an image of `width` x `height`.
    pub fn pixel_rect(&self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let w = width as f32;
        let h = height as f32;
        let x0 = (self.x0 / 1000.0 * w).round().clamp(0.0, w) as u32;
        let y0 = (self.y0 / 1000.0 * h).round().clamp(0.0, h) as u32;
        let x1 = (self.x1 / 1000.0 * w).round().clamp(0.0, w) as u32;
        let y1 = (self.y1 / 1000.0 * h).round().clamp(0.0, h) as u32;
        (x0, y0, x1, y1)
    }
}

/// Per-image record stored in the project's `Images.jsonl`: forced-check
/// areas, hidden areas, and extracted text boxes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImageRecord {
    pub key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<ImageMaskRegion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<ImageMaskRegion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<crate::ocr::ImageTextRegion>,
}

/// Bumped if the `Images.jsonl` schema changes.
pub const IMAGES_CACHE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct ImagesHeader {
    version: u32,
    kind: String,
    count: usize,
}

/// Read `Images.jsonl`. A missing file yields an empty list so a first run
/// works without any image data yet.
pub fn load_images_cache(path: &Path) -> Result<Vec<ImageRecord>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let file = std::fs::File::open(path)?;
    let mut lines = BufReader::new(file).lines();
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow!("Images.jsonl is empty"))??;
    let header: ImagesHeader = serde_json::from_str(&header_line)?;
    if header.version != IMAGES_CACHE_VERSION {
        anyhow::bail!(
            "unsupported Images.jsonl version {} (expected {})",
            header.version,
            IMAGES_CACHE_VERSION
        );
    }
    let mut records = Vec::new();
    for line in lines {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(record) = serde_json::from_str::<ImageRecord>(&line) {
            if !record.key.is_empty() {
                records.push(record);
            }
        }
    }
    Ok(records)
}

/// Write `Images.jsonl` atomically, sorted by image key.
pub fn save_images_cache(path: &Path, records: &mut [ImageRecord]) -> Result<()> {
    records.sort_by(|a, b| a.key.cmp(&b.key));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    {
        let file = std::fs::File::create(&tmp)?;
        let mut w = BufWriter::new(file);
        let header = ImagesHeader {
            version: IMAGES_CACHE_VERSION,
            kind: "images".into(),
            count: records.len(),
        };
        writeln!(w, "{}", serde_json::to_string(&header)?)?;
        for record in records.iter() {
            writeln!(w, "{}", serde_json::to_string(record)?)?;
        }
        w.flush()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Recursively list image assets under `img/` (or `www/img/` for MV-style
/// roots). Non-image files and hidden entries are ignored.
pub fn scan_image_assets(root: &Path) -> Vec<ImageAsset> {
    let mut assets = Vec::new();
    for rel_root in ["img", "www/img"] {
        let img_root = root.join(rel_root);
        if !img_root.is_dir() {
            continue;
        }
        let mut stack = vec![img_root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                if ft.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !ft.is_file() {
                    continue;
                }
                let Some(encrypted) = image_file_kind(&name) else {
                    continue;
                };
                let Ok(rel) = path.strip_prefix(root) else {
                    continue;
                };
                let rel_path = rel.to_string_lossy().replace('\\', "/");
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                assets.push(ImageAsset {
                    rel_path,
                    size,
                    encrypted,
                });
            }
        }
    }
    // KiriKiri stores images inside XP3 archives; expose them with virtual
    // paths (`g_image.xp3/03_conf/foo.png`) so preview/OCR/apply work too.
    for (rel_path, size) in crate::kirikiri::scan_xp3_image_entries(root) {
        assets.push(ImageAsset {
            rel_path,
            size,
            encrypted: false,
        });
    }
    // Ren'Py stores images in .rpa archives and/or under game/.
    for (rel_path, size) in crate::renpy::list_rpa_images(root) {
        assets.push(ImageAsset {
            rel_path,
            size,
            encrypted: false,
        });
    }
    let game_root = root.join("game");
    if game_root.is_dir() {
        fn scan_renpy_loose(dir: &Path, root: &Path, out: &mut Vec<ImageAsset>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                if path.is_dir() {
                    if ["cache", "saves", "tl"].contains(&name.as_str()) {
                        continue;
                    }
                    scan_renpy_loose(&path, root, out);
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                let is_img = [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
                    .iter()
                    .any(|ext| lower.ends_with(ext));
                if !is_img {
                    continue;
                }
                let Ok(rel) = path.strip_prefix(root) else {
                    continue;
                };
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(ImageAsset {
                    rel_path: rel.to_string_lossy().replace('\\', "/"),
                    size,
                    encrypted: false,
                });
            }
        }
        let mut loose = Vec::new();
        scan_renpy_loose(&game_root, root, &mut loose);
        // Loose files override archive entries with the same game-relative
        // path; de-dupe by rel_path keeping the first (loose) one.
        for asset in loose {
            if !assets.iter().any(|a| a.rel_path == asset.rel_path) {
                assets.push(asset);
            }
        }
    }
    assets.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    assets
}

/// Read raw image bytes plus source size/mtime, supporting both loose files
/// and entries inside KiriKiri XP3 archives.
pub fn read_image_source(
    root: &Path,
    rel_path: &str,
) -> Result<(Vec<u8>, Option<std::time::SystemTime>, u64)> {
    if let Some((archive_rel, _)) = crate::kirikiri::split_xp3_path(rel_path) {
        let bytes = crate::kirikiri::read_archive_entry_bytes(root, rel_path)?;
        let mtime = std::fs::metadata(root.join(archive_rel))
            .and_then(|m| m.modified())
            .ok();
        let size = bytes.len() as u64;
        return Ok((bytes, mtime, size));
    }
    if let Some((archive_rel, _)) = crate::renpy::split_archive_path(rel_path) {
        let bytes = crate::renpy::read_archive_entry_bytes(root, rel_path)?;
        let mtime = std::fs::metadata(root.join(archive_rel))
            .and_then(|m| m.modified())
            .ok();
        let size = bytes.len() as u64;
        return Ok((bytes, mtime, size));
    }
    let src_path = root.join(rel_path);
    let meta = std::fs::metadata(&src_path)
        .with_context(|| format!("missing image {}", src_path.display()))?;
    let src_size = meta.len();
    let mtime = meta.modified().ok();
    let bytes = std::fs::read(&src_path)
        .with_context(|| format!("failed to read {}", src_path.display()))?;
    Ok((bytes, mtime, src_size))
}

/// True when `data` starts with a KiriKiri TLG container/stream signature.
pub fn is_tlg_bytes(data: &[u8]) -> bool {
    data.starts_with(b"TLG0.0\x00sds\x1a")
        || data.starts_with(b"TLG5.0\0")
        || data.starts_with(b"TLG6.0\0")
        || data.starts_with(b"TLG5.0\xab")
        || data.starts_with(b"XXXYYY")
        || data.starts_with(b"XXXZZZ")
        || data.starts_with(b"JKMXE8")
}

/// Decode a TLG5/TLG6 image (including TLG0.0 `sds` wrappers) to RGBA.
pub fn decode_tlg_image(raw: &[u8]) -> Result<image::DynamicImage> {
    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        TlgReader::new(Cursor::new(raw)).read_to_image()
    }))
    .map_err(|_| anyhow!("TLG decoder panicked on malformed or unsupported data"))?;
    let (img, _tags) = decoded.map_err(|e| anyhow!("failed to decode TLG image: {e}"))?;
    Ok(img)
}

fn decode_tlg_to_png(raw: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let img = decode_tlg_image(raw)?;
    let (width, height) = img.dimensions();
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .context("failed to encode TLG preview PNG")?;
    Ok((png, width, height))
}

/// Encode an edited image back to TLG, preserving the original container's
/// TLG5/TLG6 flavour and tags. Older KiriKiri engines only decode the flavour
/// they shipped with; converting TLG5 -> TLG6 can make those games fail to
/// load system images and render a black screen.
pub fn encode_tlg_image(original: &[u8], img: &image::DynamicImage) -> Result<Vec<u8>> {
    let tags = TlgReader::new(Cursor::new(original))
        .read()
        .map(|(_, _, tags)| tags)
        .unwrap_or_default();
    let tlg_type = tlg::helper::get_tlg_type(&mut Cursor::new(original))
        .ok()
        .flatten()
        .unwrap_or(TlgType::Tlg6);
    let writer = TlgWriter::from_image(img, tags, tlg_type)
        .map_err(|e| anyhow!("failed to create TLG encoder: {e}"))?;
    let mut out = Cursor::new(Vec::new());
    writer
        .write_to(&mut out)
        .map_err(|e| anyhow!("failed to encode TLG image: {e}"))?;
    Ok(out.into_inner())
}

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

fn jpeg_dimensions(data: &[u8]) -> (Option<u32>, Option<u32>) {
    let mut i = 2usize;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        i += 2;
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if marker == 0xDA || marker == 0x01 {
            break;
        }
        if i + 2 > data.len() {
            break;
        }
        let len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if len < 2 || i + len > data.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
        );
        if is_sof && len >= 7 {
            let height = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
            let width = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            return (Some(width), Some(height));
        }
        i += len;
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mima-images-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn fake_png(width: u32, height: u32) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
        data.extend_from_slice(&13u32.to_be_bytes()); // IHDR length
        data.extend_from_slice(b"IHDR");
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&height.to_be_bytes());
        data.extend_from_slice(&[8, 6, 0, 0, 0]);
        data.extend_from_slice(&[0, 0, 0, 0]); // fake CRC, padding beyond 24 bytes
        data
    }

    #[test]
    fn scans_and_decrypts_image_assets() {
        let root = temp_root("scan");
        let key_hex = "00112233445566778899aabbccddeeff";
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(
            root.join("data/System.json"),
            serde_json::json!({"encryptionKey": key_hex, "hasEncryptedImages": true})
                .to_string(),
        )
        .unwrap();
        std::fs::write(pics.join("notes.txt"), b"not an image").unwrap();

        let plain = fake_png(1157, 874);
        std::fs::write(pics.join("plain.png"), &plain).unwrap();

        let key: [u8; 16] = std::array::from_fn(|i| {
            u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap()
        });
        let mut body = plain.clone();
        for (i, b) in key.iter().enumerate() {
            body[i] ^= *b;
        }
        let mut encrypted = RPGMV_HEADER.to_vec();
        encrypted.extend_from_slice(&body);
        std::fs::write(pics.join("secret.png_"), &encrypted).unwrap();

        let assets = scan_image_assets(&root);
        let paths: Vec<&str> = assets.iter().map(|a| a.rel_path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["img/pictures/plain.png", "img/pictures/secret.png_"]
        );
        assert!(!assets[0].encrypted);
        assert!(assets[1].encrypted);

        let info = load_image_preview(&root, "img/pictures/secret.png_").unwrap();
        assert!(info.encrypted);
        assert_eq!(info.format, "PNG");
        assert_eq!(info.width, Some(1157));
        assert_eq!(info.height, Some(874));
        assert_eq!(std::fs::read(&info.cache_path).unwrap(), plain);

        let plain_info = load_image_preview(&root, "img/pictures/plain.png").unwrap();
        assert!(!plain_info.encrypted);
        assert_eq!(std::fs::read(&plain_info.cache_path).unwrap(), plain);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_decrypted_images_into_game_extract_folder() {
        let root = temp_root("export");
        let key_hex = "00112233445566778899aabbccddeeff";
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(
            root.join("data/System.json"),
            serde_json::json!({"encryptionKey": key_hex, "hasEncryptedImages": true})
                .to_string(),
        )
        .unwrap();
        let plain = fake_png(64, 32);
        std::fs::write(pics.join("plain.png"), &plain).unwrap();
        let key: [u8; 16] = std::array::from_fn(|i| {
            u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap()
        });
        let mut body = plain.clone();
        for (i, b) in key.iter().enumerate() {
            body[i] ^= *b;
        }
        let mut encrypted = RPGMV_HEADER.to_vec();
        encrypted.extend_from_slice(&body);
        std::fs::write(pics.join("secret.png_"), &encrypted).unwrap();

        let export_root = export_root_for_game(&root);
        assert_eq!(export_root, root.join("extract"));
        let exported = export_image(&root, "img/pictures/secret.png_", &export_root).unwrap();
        assert_eq!(exported, export_root.join("img/pictures/secret.png"));
        assert_eq!(std::fs::read(&exported).unwrap(), plain);
        let exported_plain =
            export_image(&root, "img/pictures/plain.png", &export_root).unwrap();
        assert_eq!(
            exported_plain,
            export_root.join("img/pictures/plain.png")
        );
        assert_eq!(std::fs::read(&exported_plain).unwrap(), plain);

        // MV loaded root is www; export still lands next to the exe.
        let mv = temp_root("export-mv");
        std::fs::create_dir_all(mv.join("www/img/pictures")).unwrap();
        std::fs::write(mv.join("Game.exe"), b"MZ").unwrap();
        assert_eq!(
            export_root_for_game(&mv.join("www")),
            mv.join("extract")
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&mv);
    }

    #[test]
    fn tlg_reencode_preserves_original_flavour() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 128, 0, 255]),
        ));
        for kind in [TlgType::Tlg5, TlgType::Tlg6] {
            let writer = TlgWriter::from_image(&img, std::collections::HashMap::new(), kind)
                .unwrap();
            let mut original = Cursor::new(Vec::new());
            writer.write_to(&mut original).unwrap();
            let original = original.into_inner();
            let encoded = encode_tlg_image(&original, &img).unwrap();
            assert_eq!(
                tlg::helper::get_tlg_type(&mut Cursor::new(&encoded)).unwrap(),
                Some(kind)
            );
            let decoded = decode_tlg_image(&encoded).unwrap();
            assert_eq!(decoded.dimensions(), (2, 2));
        }
    }

    #[test]
    fn images_jsonl_roundtrip() {
        let root = temp_root("cache");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("Images.jsonl");
        let mut records = vec![
            ImageRecord {
                key: "img/pictures/b.png_".into(),
                include: vec![ImageMaskRegion {
                    x0: 10.0,
                    y0: 20.0,
                    x1: 30.0,
                    y1: 40.0,
                    name: String::new(),
                }],
                exclude: Vec::new(),
                texts: Vec::new(),
            },
            ImageRecord {
                key: "img/pictures/a.png_".into(),
                include: Vec::new(),
                exclude: vec![ImageMaskRegion {
                    x0: 1.0,
                    y0: 2.0,
                    x1: 3.0,
                    y1: 4.0,
                    name: String::new(),
                }],
                texts: vec![crate::ocr::ImageTextRegion {
                    text: "SR".into(),
                    x0: 100.0,
                    y0: 200.0,
                    x1: 300.0,
                    y1: 400.0,
                    translation: Some("Mini Guard".into()),
                    font: Some("mplus-1m-regular.woff".into()),
                    fill_color: Some("#ffd166".into()),
                    outline_color: Some("none".into()),
                    ai_fill_color: Some("#efefef".into()),
                    ai_outline_color: Some("#222222".into()),
                    rotation: Some(12.5),
                    ai_rotation: Some(-8.0),
                            wrap: false,
                            font_size: None,
        }],
            },
        ];
        save_images_cache(&path, &mut records).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let header: serde_json::Value =
            serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header["version"], 1);
        assert_eq!(header["kind"], "images");
        assert_eq!(header["count"], 2);

        let loaded = load_images_cache(&path).unwrap();
        // Saved sorted by key.
        assert_eq!(loaded[0].key, "img/pictures/a.png_");
        assert_eq!(loaded[1].key, "img/pictures/b.png_");
        assert_eq!(loaded[0].texts[0].text, "SR");
        assert_eq!(loaded[0].texts[0].translation.as_deref(), Some("Mini Guard"));
        assert_eq!(
            loaded[0].texts[0].font.as_deref(),
            Some("mplus-1m-regular.woff")
        );
        assert_eq!(loaded[0].texts[0].fill_color.as_deref(), Some("#ffd166"));
        assert_eq!(loaded[0].texts[0].outline_color.as_deref(), Some("none"));
        assert_eq!(loaded[0].texts[0].ai_fill_color.as_deref(), Some("#efefef"));
        assert_eq!(loaded[0].texts[0].ai_outline_color.as_deref(), Some("#222222"));
        assert_eq!(loaded[0].texts[0].rotation, Some(12.5));
        assert_eq!(loaded[0].texts[0].ai_rotation, Some(-8.0));
        assert_eq!(loaded[0].exclude[0].x1, 3.0);
        assert_eq!(loaded[1].include[0].y1, 40.0);

        assert!(load_images_cache(&root.join("missing.jsonl"))
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn images_jsonl_accepts_old_records_and_translations() {
        let root = temp_root("cache-old");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("Images.jsonl");
        let old_header = r#"{"version":1,"kind":"images","count":1}"#;
        let old_record = r#"{"key":"img/pictures/a.png_","include":[{"x0":100.0,"y0":200.0,"x1":300.0,"y1":400.0}],"texts":[{"text":"SR","x0":10.0,"y0":20.0,"x1":30.0,"y1":40.0}]}"#;
        std::fs::write(&path, format!("{old_header}\n{old_record}\n")).unwrap();
        let loaded = load_images_cache(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].include[0].name.is_empty());
        assert_eq!(
            loaded[0].include[0].pixel_rect(1000, 1000),
            (100, 200, 300, 400)
        );
        assert!(loaded[0].texts[0].translation.is_none());

        let mut records = loaded;
        records[0].include[0].name = "badge".into();
        records[0].texts[0].translation = Some("SR".into());
        save_images_cache(&path, &mut records).unwrap();
        let loaded = load_images_cache(&path).unwrap();
        assert_eq!(loaded[0].include[0].name, "badge");
        assert_eq!(
            loaded[0].texts[0].translation.as_deref(),
            Some("SR")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_view_preview_blocks_hidden_pixels() {
        let root = temp_root("ai-view");
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        let mut img = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 50, 50, 255]));
        for y in 20..40 {
            for x in 20..40 {
                img.put_pixel(x, y, image::Rgba([10, 240, 10, 255]));
            }
        }
        let src = pics.join("test.png");
        image::DynamicImage::ImageRgba8(img).save(&src).unwrap();
        let mask = ImageMaskRegion {
            x0: 200.0,
            y0: 200.0,
            x1: 400.0,
            y1: 400.0,
            name: String::new(),
        };
        let path = ai_view_preview(&root, "img/pictures/test.png", &[mask]).unwrap();
        let seen = image::open(&path).unwrap().to_rgba8();
        assert_eq!(seen.get_pixel(25, 25).0, [96, 96, 96, 255]);
        assert_eq!(seen.get_pixel(5, 5).0, [200, 50, 50, 255]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
