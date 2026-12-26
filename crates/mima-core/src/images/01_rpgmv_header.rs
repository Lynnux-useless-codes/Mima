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
    // TyranoScript stores images in Electron app.asar or loose data/* trees.
    for (rel_path, size) in crate::tyrano::scan_asar_image_entries(root) {
        assets.push(ImageAsset {
            rel_path,
            size,
            encrypted: false,
        });
    }
    for (rel_path, size) in crate::tyrano::scan_loose_image_entries(root) {
        if !assets.iter().any(|a| a.rel_path == rel_path) {
            assets.push(ImageAsset {
                rel_path,
                size,
                encrypted: false,
            });
        }
    }
    // Artemis Engine stores images in PF8 archives (and split continuation
    // parts) exposed as `archive.pfs/image/...` virtual paths.
    for (rel_path, size) in crate::artemis::scan_pf8_image_entries(root) {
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
    if let Some((archive_rel, _)) = crate::tyrano::split_tyrano_path(rel_path) {
        let bytes = crate::tyrano::read_archive_entry_bytes(root, rel_path)?;
        let mtime = std::fs::metadata(root.join(archive_rel))
            .and_then(|m| m.modified())
            .ok();
        let size = bytes.len() as u64;
        return Ok((bytes, mtime, size));
    }
    if let Some((archive_rel, _)) = crate::artemis::split_artemis_path(rel_path) {
        let bytes = crate::artemis::read_archive_entry_bytes(root, rel_path)?;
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

