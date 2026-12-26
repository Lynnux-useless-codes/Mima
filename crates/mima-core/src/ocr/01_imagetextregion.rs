/// Horizontal text alignment inside the detected text box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageTextAlign {
    Left,
    Center,
    Right,
}

/// One detected piece of text and its bounding box, normalized to 0..1000
/// relative to the image width/height.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ImageTextRegion {
    pub text: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    /// Optional user style overrides. `None` means auto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    /// None = auto, Some("none") = no outline, Some("#rrggbb") = explicit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<String>,
    /// Optional color hints returned by the vision OCR model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_fill_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_outline_color: Option<String>,
    /// Optional user rotation override in degrees (-180..180, clockwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
    /// Optional rotation hint returned by the vision OCR model, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_rotation: Option<f32>,
    /// Word-wrap the translated text across multiple lines to fit the box.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
    /// Optional manual text size in pixels; None = auto-fit to the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// Optional horizontal alignment override; None = center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<ImageTextAlign>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl ImageTextRegion {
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

/// Options for [`extract_image_text`].
pub struct OcrOptions<'a> {
    pub ai: &'a crate::provider::ProviderConfig,
    /// Local analytics attribution (optional empty strings are allowed).
    pub project_id: &'a str,
    pub project_name: &'a str,
    pub project_path: &'a str,
}

const OCR_PROMPT: &str = r##"You are an OCR engine for a game UI image. Extract every visible piece of text, exactly as shown, without translating or explaining.
{DIMS}This may be a layered UI asset on a transparent canvas. Include ALL labels, rarity badges and short abbreviations in badges or corners (for example SR, R, SSR, HP, MP), names, dialogue lines, button labels, and numbers/prices. Do not skip small, stylized, or outlined text.
Return JSON only (no markdown, no commentary) in this exact shape:
{"items":[{"text":"exact text as shown","bbox":[x0,y0,x1,y1],"fill":"#ffffff","outline":"#1e3a5f","rotation":0}]}
bbox is the text bounding box in normalized 0..1000 coordinates relative to the full image: x0,y0 is the top-left corner, x1,y1 is the bottom-right corner.
Also include optional "fill" and "outline" hex colors (#rrggbb) for the text fill and its outline/shadow; use "" for outline if there is none.
Also include optional "rotation" in degrees from -180 to 180 for text tilted relative to horizontal: 0 is normal horizontal text, positive tilts clockwise (right side lower), negative tilts counter-clockwise. Color and rotation hints are only hints, do not let them change the text or boxes.
Keep each distinct text block as one item. Preserve the original language, casing, and punctuation. If there is no text, return {"items":[]}."##;

fn ocr_prompt(width: u32, height: u32) -> String {
    let dims = if width > 0 && height > 0 {
        format!("The full image is {width}x{height} pixels. ")
    } else {
        String::new()
    };
    OCR_PROMPT.replace("{DIMS}", &dims)
}

/// Decrypt/prepare `rel_path` and ask a vision model to extract its text.
pub fn extract_image_text(
    root: &Path,
    rel_path: &str,
    opts: &OcrOptions,
) -> Result<Vec<ImageTextRegion>> {
    extract_image_text_with_regions(root, rel_path, opts, &[], &[])
}

/// Extract only text inside one user-selected check area. This sends a single
/// upscaled crop (with hidden areas masked) to the vision model instead of the
/// whole image, making a targeted OCR pass much faster.
pub fn extract_image_text_in_mask(
    root: &Path,
    rel_path: &str,
    opts: &OcrOptions,
    mask: &ImageMaskRegion,
    exclude: &[ImageMaskRegion],
) -> Result<Vec<ImageTextRegion>> {
    opts.ai.require_vision()?;
    let preview = crate::images::load_image_preview(root, rel_path)?;
    let preview_bytes = std::fs::read(&preview.cache_path)
        .with_context(|| format!("failed to read preview {}", preview.cache_path.display()))?;
    let mut img = image::load_from_memory(&preview_bytes)
        .with_context(|| format!("failed to decode preview for {rel_path}"))?
        .to_rgba8();
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 {
        bail!("image {rel_path} has no dimensions");
    }
    if !exclude.is_empty() {
        apply_exclude_masks(&mut img, exclude);
    }
    let rect = mask.pixel_rect(width, height);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;
    let mut regions = ocr_rect_all(&img, rect, &client, opts)?;
    sort_regions(&mut regions);
    drop_contained_duplicates(&mut regions);
    Ok(regions)
}

/// Extract image text with forced-check (`include`) areas and hidden
/// (`exclude`) areas. Excluded pixels are masked out before any AI request,
/// and include areas get an extra targeted OCR pass so text there is always
/// checked.
pub fn extract_image_text_with_regions(
    root: &Path,
    rel_path: &str,
    opts: &OcrOptions,
    include: &[ImageMaskRegion],
    exclude: &[ImageMaskRegion],
) -> Result<Vec<ImageTextRegion>> {
    opts.ai.require_vision()?;
    let preview = crate::images::load_image_preview(root, rel_path)?;
    let preview_bytes = std::fs::read(&preview.cache_path)
        .with_context(|| format!("failed to read preview {}", preview.cache_path.display()))?;
    let width = preview.width.unwrap_or(0);
    let height = preview.height.unwrap_or(0);

    let original = image::load_from_memory(&preview_bytes)
        .ok()
        .map(|decoded| decoded.to_rgba8());
    let ai_image = original.as_ref().map(|orig| {
        let mut masked = orig.clone();
        apply_exclude_masks(&mut masked, exclude);
        masked
    });
    let ai_bytes = ai_image
        .as_ref()
        .and_then(|img| encode_rgba_png(img))
        .unwrap_or_else(|| preview_bytes.clone());

    // Keep a copy of the exact (masked) image sent to the vision model so it
    // can be inspected at <game>/.mima/tmp/prompt.png.
    let prompt_path = root.join(".mima").join("tmp").join("prompt.png");
    if let Some(dir) = prompt_path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&prompt_path, &ai_bytes);

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;
    let content = request_ocr(
        &client,
        opts,
        ocr_prompt(width, height),
        &ai_bytes,
    )?;
    let mut regions = parse_ocr_answer(&content, width, height)?;

    if let Some(orig) = &original {
        let ai = ai_image.as_ref().unwrap_or(orig);
        refine_regions(orig, ai, &mut regions, &client, opts);
        regions.retain(|region| !region_excluded_by_masks(region, exclude));
        for mask in include {
            let rect = mask.pixel_rect(width, height);
            for found in ocr_rect_all(ai, rect, &client, opts).unwrap_or_default() {
                if region_excluded_by_masks(&found, exclude) {
                    continue;
                }
                if !is_duplicate_region(&regions, &found) {
                    regions.push(found);
                }
            }
        }
        sort_regions(&mut regions);
    } else {
        regions.retain(|region| !region_excluded_by_masks(region, exclude));
    }
    drop_contained_duplicates(&mut regions);
    Ok(regions)
}

/// Vision models sometimes emit a tiny bogus sub-item (e.g. a romanized
/// fragment) inside a real text line's box. Drop regions mostly contained in
/// a much larger region.
fn drop_contained_duplicates(regions: &mut Vec<ImageTextRegion>) {
    if regions.len() < 2 {
        return;
    }
    let area = |r: &ImageTextRegion| -> f32 {
        (r.x1 - r.x0).max(0.0) * (r.y1 - r.y0).max(0.0)
    };
    let areas: Vec<f32> = regions.iter().map(area).collect();
    let mut keep = vec![true; regions.len()];
    for i in 0..regions.len() {
        if areas[i] <= 0.0 {
            continue;
        }
        for j in 0..regions.len() {
            if i == j || areas[j] <= areas[i] * 4.0 {
                continue;
            }
            let ix = (regions[i].x1.min(regions[j].x1)
                - regions[i].x0.max(regions[j].x0))
            .max(0.0);
            let iy = (regions[i].y1.min(regions[j].y1)
                - regions[i].y0.max(regions[j].y0))
            .max(0.0);
            if ix * iy >= areas[i] * 0.8 {
                keep[i] = false;
                break;
            }
        }
    }
    let mut idx = 0usize;
    regions.retain(|_| {
        let k = keep[idx];
        idx += 1;
        k
    });
}

fn sort_regions(regions: &mut [ImageTextRegion]) {
    regions.sort_by(|a, b| {
        a.y0.partial_cmp(&b.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.x0.partial_cmp(&b.x0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
}

fn encode_rgba_png(img: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some(bytes)
}

/// Replace pixels inside hidden/excluded regions with flat gray so the AI
/// never receives the real artwork or text there.
fn apply_exclude_masks(img: &mut image::RgbaImage, exclude: &[ImageMaskRegion]) {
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
}

/// True when a detected text region lies mostly inside (or is centred in) a
/// hidden mask.
pub fn region_covered_by_mask(region: &ImageTextRegion, mask: &ImageMaskRegion) -> bool {
    let ix = (region.x1.min(mask.x1) - region.x0.max(mask.x0)).max(0.0);
    let iy = (region.y1.min(mask.y1) - region.y0.max(mask.y0)).max(0.0);
    let area = ((region.x1 - region.x0) * (region.y1 - region.y0)).max(0.0);
    let cx = (region.x0 + region.x1) / 2.0;
    let cy = (region.y0 + region.y1) / 2.0;
    let center_in = cx >= mask.x0 && cx <= mask.x1 && cy >= mask.y0 && cy <= mask.y1;
    center_in || (area > 0.0 && ix * iy >= area * 0.5)
}

fn region_excluded_by_masks(region: &ImageTextRegion, exclude: &[ImageMaskRegion]) -> bool {
    exclude
        .iter()
        .any(|mask| region_covered_by_mask(region, mask))
}

fn is_duplicate_region(existing: &[ImageTextRegion], candidate: &ImageTextRegion) -> bool {
    let want = normalize_ocr_text(&candidate.text);
    existing.iter().any(|r| {
        if normalize_ocr_text(&r.text) != want {
            return false;
        }
        let ix = (r.x1.min(candidate.x1) - r.x0.max(candidate.x0)).max(0.0);
        let iy = (r.y1.min(candidate.y1) - r.y0.max(candidate.y0)).max(0.0);
        let min_area = ((r.x1 - r.x0) * (r.y1 - r.y0))
            .min((candidate.x1 - candidate.x0) * (candidate.y1 - candidate.y0))
            .max(0.001);
        if ix * iy / min_area >= 0.25 {
            return true;
        }
        let rcx = (r.x0 + r.x1) / 2.0;
        let rcy = (r.y0 + r.y1) / 2.0;
        let ccx = (candidate.x0 + candidate.x1) / 2.0;
        let ccy = (candidate.y0 + candidate.y1) / 2.0;
        ((rcx - ccx).powi(2) + (rcy - ccy).powi(2)).sqrt() < 20.0
    })
}

/// Flatten a crop, upscale it for the vision model, and encode it as PNG.
fn prepare_crop_png(
    img: &image::RgbaImage,
    cx0: u32,
    cy0: u32,
    cw: u32,
    ch: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    if cw < 4 || ch < 4 {
        return None;
    }
    let mut crop = image::RgbImage::new(cw, ch);
    for y in 0..ch {
        for x in 0..cw {
            let [r, g, b, a] = img.get_pixel(cx0 + x, cy0 + y).0;
            let af = a as u32;
            let blend = |c: u8| ((c as u32 * af + 64 * (255 - af)) / 255) as u8;
            crop.put_pixel(x, y, image::Rgb([blend(r), blend(g), blend(b)]));
        }
    }
    let max_dim = cw.max(ch);
    let scale = (640 / max_dim.max(1)).clamp(1, 6);
    let scaled = if scale > 1 {
        image::imageops::resize(
            &crop,
            cw * scale,
            ch * scale,
            image::imageops::FilterType::Triangle,
        )
    } else {
        crop
    };
    let (sw, sh) = scaled.dimensions();
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgb8(scaled)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some((png_bytes, sw, sh))
}

