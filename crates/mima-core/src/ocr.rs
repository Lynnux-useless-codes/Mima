//! Detect and extract text baked into game images using the active
//! vision-capable AI provider.

use crate::images::ImageMaskRegion;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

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

/// Run a targeted OCR pass on one rectangle (e.g. a user-drawn forced-check
/// area) and map the results back to full-image normalized coordinates.
fn ocr_rect_all(
    img: &image::RgbaImage,
    rect: (u32, u32, u32, u32),
    client: &reqwest::blocking::Client,
    opts: &OcrOptions,
) -> Result<Vec<ImageTextRegion>> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Ok(Vec::new());
    }
    let pad = 4i32;
    let cx0 = (rect.0 as i32 - pad).clamp(0, w as i32 - 1) as u32;
    let cy0 = (rect.1 as i32 - pad).clamp(0, h as i32 - 1) as u32;
    let cx1 = (rect.2 as i32 + pad).clamp(1, w as i32) as u32;
    let cy1 = (rect.3 as i32 + pad).clamp(1, h as i32) as u32;
    let cw = cx1.saturating_sub(cx0);
    let ch = cy1.saturating_sub(cy0);
    let Some((png_bytes, sw, sh)) = prepare_crop_png(img, cx0, cy0, cw, ch) else {
        return Ok(Vec::new());
    };
    let prompt = ocr_prompt(sw, sh);
    let content = request_ocr(client, opts, prompt, &png_bytes)?;
    let crop_regions = parse_ocr_answer(&content, sw, sh)?;
    let mut out = Vec::new();
    for r in crop_regions {
        let x0 = (cx0 as f32 + r.x0 / 1000.0 * cw as f32) / w as f32 * 1000.0;
        let y0 = (cy0 as f32 + r.y0 / 1000.0 * ch as f32) / h as f32 * 1000.0;
        let x1 = (cx0 as f32 + r.x1 / 1000.0 * cw as f32) / w as f32 * 1000.0;
        let y1 = (cy0 as f32 + r.y1 / 1000.0 * ch as f32) / h as f32 * 1000.0;
        if x1 > x0 && y1 > y0 {
            out.push(ImageTextRegion {
                text: r.text,
                x0: x0.max(0.0),
                y0: y0.max(0.0),
                x1: x1.min(1000.0),
                y1: y1.min(1000.0),
                translation: None,
                font: None,
                fill_color: None,
                outline_color: None,
                ai_fill_color: r.ai_fill_color,
                ai_outline_color: r.ai_outline_color,
                rotation: None,
                ai_rotation: r.ai_rotation,
                        wrap: false,
                        font_size: None,
        });
        }
    }
    Ok(out)
}

fn request_ocr(
    client: &reqwest::blocking::Client,
    opts: &OcrOptions,
    prompt: String,
    image_bytes: &[u8],
) -> Result<String> {
    let reply = opts
        .ai
        .chat_image_reply(client, &prompt, image_bytes, 0.1, 1500)?;
    let token_total = reply.tokens.input
        + reply.tokens.output
        + reply.tokens.reasoning
        + reply.tokens.cache_read
        + reply.tokens.cache_write;
    if token_total > 0 {
        crate::analytics::record_analytics_event(crate::analytics::AnalyticsEvent {
            operation: "ocr".into(),
            tokens: reply.tokens,
            tokens_estimated: reply.estimated,
            project_id: opts.project_id.to_string(),
            project_name: opts.project_name.to_string(),
            project_path: opts.project_path.to_string(),
            provider: opts.ai.provider.id().to_string(),
            model: opts.ai.model.clone(),
            ..Default::default()
        });
    }
    Ok(reply.text)
}

fn is_badge_like_text(text: &str) -> bool {
    let t = text.trim();
    let len = t.chars().count();
    (1..=4).contains(&len)
        && t.chars()
            .all(|c| c.is_ascii_alphabetic() || c == '+')
}

fn normalize_ocr_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Snap the vision model's approximate boxes to actual text pixels:
/// - translucent text layers: the bounding box of non-transparent pixels
/// - light/white text on artwork: the bounding box of bright pixels
/// - badge-like/colored text (or boxes that pixel-snapping cannot refine):
///   a second OCR pass on a zoomed crop gives cleaner coordinates.
fn refine_regions(
    img: &image::RgbaImage,
    ai_img: &image::RgbaImage,
    regions: &mut [ImageTextRegion],
    client: &reqwest::blocking::Client,
    opts: &OcrOptions,
) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    // Whole-image line detection gives exact boxes for white text on art and
    // for dark text on transparent text layers, regardless of how loose or
    // shifted the vision model's coordinates were.
    let bright_lines = detect_text_lines(img, false);
    let alpha_lines = detect_text_lines(img, true);

    let debug = std::env::var_os("MIMA_OCR_DEBUG").is_some();
    for region in regions.iter_mut() {
        let badge_like = is_badge_like_text(&region.text);
        let use_alpha = region_is_transparent_layer(img, region);
        let raw_px = region.pixel_rect(w, h);
        if debug {
            eprintln!(
                "[ocr] raw {:?} @{},{}, {}x{}",
                region.text,
                raw_px.0,
                raw_px.1,
                raw_px.2.saturating_sub(raw_px.0),
                raw_px.3.saturating_sub(raw_px.1)
            );
        }
        let lines = if use_alpha { &alpha_lines } else { &bright_lines };
        let rotated = region
            .ai_rotation
            .map(|r| r.abs() > 4.0)
            .unwrap_or(false);
        // Rotated/tilted lettering breaks the horizontal pixel-line snapper
        // and bright-text heuristic (gradients, outlines and nearby shiny
        // art confuse them), so keep the model's full-axis box for these.
        if rotated && !badge_like {
            if debug {
                eprintln!("[ocr]   keep rotated model box");
            }
            continue;
        }
        if !badge_like && !rotated {
            if let Some(bbox) = pick_line_for_px(raw_px, lines) {
                set_region_from_pixel_box(region, bbox, w, h);
                if debug {
                    eprintln!("[ocr]   line match {bbox:?}");
                }
                continue;
            }
        }
        let refined = refine_region_box(img, region);
        let mut crop = refine_region_with_crop(ai_img, region, client, opts);
        if crop.is_none() && badge_like {
            crop = refine_region_with_crop(ai_img, region, client, opts);
        }
        if debug {
            eprintln!("[ocr]   refined {refined:?} crop {crop:?}");
        }
        if !badge_like && !rotated {
            let mut snapped = false;
            for cand in [refined, crop].into_iter().flatten() {
                let cand_px = normalized_to_pixel_box(cand, w, h);
                if !box_is_plausible(raw_px, cand_px) {
                    continue;
                }
                if let Some(bbox) = pick_line_for_px(cand_px, lines) {
                    if box_is_plausible(raw_px, bbox) {
                        set_region_from_pixel_box(region, bbox, w, h);
                        if debug {
                            eprintln!("[ocr]   candidate -> line match {bbox:?}");
                        }
                        snapped = true;
                        break;
                    }
                }
            }
            if snapped {
                continue;
            }
        }
        let raw_center = box_center(raw_px);
        let mut best: Option<(f32, (f32, f32, f32, f32))> = None;
        for cand in [refined, crop].into_iter().flatten() {
            let px_box = normalized_to_pixel_box(cand, w, h);
            if !box_is_plausible(raw_px, px_box) {
                continue;
            }
            let center = box_center(px_box);
            let dist = ((center.0 - raw_center.0).powi(2)
                + (center.1 - raw_center.1).powi(2))
            .sqrt();
            if best.map_or(true, |(best_dist, _)| dist < best_dist) {
                best = Some((dist, cand));
            }
        }
        if let Some((_, (x0, y0, x1, y1))) = best {
            region.x0 = x0;
            region.y0 = y0;
            region.x1 = x1;
            region.y1 = y1;
        }
    }
}

fn set_region_from_pixel_box(
    region: &mut ImageTextRegion,
    bbox: (u32, u32, u32, u32),
    w: u32,
    h: u32,
) {
    region.x0 = bbox.0 as f32 * 1000.0 / w as f32;
    region.y0 = bbox.1 as f32 * 1000.0 / h as f32;
    region.x1 = (bbox.2 + 1) as f32 * 1000.0 / w as f32;
    region.y1 = (bbox.3 + 1) as f32 * 1000.0 / h as f32;
}

fn normalized_to_pixel_box(
    bbox: (f32, f32, f32, f32),
    w: u32,
    h: u32,
) -> (u32, u32, u32, u32) {
    let x = |v: f32, max: u32| {
        (v / 1000.0 * max as f32).round().clamp(0.0, max as f32) as u32
    };
    (x(bbox.0, w), x(bbox.1, h), x(bbox.2, w), x(bbox.3, h))
}

fn box_center(bbox: (u32, u32, u32, u32)) -> (f32, f32) {
    (
        (bbox.0 as f32 + bbox.2 as f32) / 2.0,
        (bbox.1 as f32 + bbox.3 as f32) / 2.0,
    )
}

/// Reject candidate boxes that are implausibly bigger than the model's rough
/// box or that do not overlap it at all.
fn box_is_plausible(
    raw: (u32, u32, u32, u32),
    candidate: (u32, u32, u32, u32),
) -> bool {
    let rw = raw.2.saturating_sub(raw.0) as f32;
    let rh = raw.3.saturating_sub(raw.1) as f32;
    let cw = candidate.2.saturating_sub(candidate.0) as f32;
    let ch = candidate.3.saturating_sub(candidate.1) as f32;
    if rw < 1.0 || rh < 1.0 || cw < 2.0 || ch < 2.0 {
        return false;
    }
    if cw > (rw * 1.8).max(rw + 40.0) || ch > (rh * 1.5).max(rh + 16.0) {
        return false;
    }
    let raw_area = rw * rh;
    let cand_area = cw * ch;
    if cand_area < raw_area * 0.15 {
        return false;
    }
    let ox = candidate.2.min(raw.2) as i64 - candidate.0.max(raw.0) as i64;
    let oy = candidate.3.min(raw.3) as i64 - candidate.1.max(raw.1) as i64;
    if ox <= 0 || oy <= 0 {
        return false;
    }
    let overlap = (ox * oy) as f32;
    if overlap < raw_area.min(cand_area) * 0.30 {
        return false;
    }
    true
}

/// Detect horizontal text-line boxes from a pixel mask.
/// `use_alpha = true` finds non-transparent pixels (text-only layers);
/// otherwise it finds bright near-white pixels (outlined light text).
fn detect_text_lines(img: &image::RgbaImage, use_alpha: bool) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    let wi = w as usize;
    let hi = h as usize;
    if wi == 0 || hi == 0 {
        return Vec::new();
    }
    let pixels = wi * hi;
    let raw = img.as_raw();
    let mut mask = vec![false; pixels];
    for y in 0..hi {
        for x in 0..wi {
            let i = (y * wi + x) * 4;
            let (r, g, b, a) = (raw[i], raw[i + 1], raw[i + 2], raw[i + 3]);
            mask[y * wi + x] = if use_alpha {
                a > 32
            } else {
                a > 128 && r > 210 && g > 210 && b > 210
            };
        }
    }

    let mut visited = vec![false; pixels];
    let mut comps: Vec<(u32, u32, u32, u32, u64)> = Vec::new();
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for sy in 0..h {
        for sx in 0..w {
            let start = sy as usize * wi + sx as usize;
            if !mask[start] || visited[start] {
                continue;
            }
            stack.clear();
            stack.push((sx, sy));
            visited[start] = true;
            let (mut x0, mut y0, mut x1, mut y1) = (sx, sy, sx, sy);
            let mut count = 0u64;
            while let Some((x, y)) = stack.pop() {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                count += 1;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let ni = ny as usize * wi + nx as usize;
                        if mask[ni] && !visited[ni] {
                            visited[ni] = true;
                            stack.push((nx as u32, ny as u32));
                        }
                    }
                }
            }
            if count >= 2 {
                comps.push((x0, y0, x1, y1, count));
            }
        }
    }
    if comps.is_empty() || comps.len() > 4000 {
        return Vec::new();
    }

    let n = comps.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while parent[r] != r {
            r = parent[r];
        }
        let mut c = x;
        while parent[c] != c {
            let next = parent[c];
            parent[c] = r;
            c = next;
        }
        r
    }
    for i in 0..n {
        for j in (i + 1)..n {
            let a = comps[i];
            let b = comps[j];
            let overlap_y = a.3.min(b.3) as i64 - a.1.max(b.1) as i64 + 1;
            if overlap_y <= 0 {
                continue;
            }
            let ah = (a.3 - a.1 + 1) as f32;
            let bh = (b.3 - b.1 + 1) as f32;
            if (overlap_y as f32) < ah.min(bh) * 0.45 {
                continue;
            }
            let gap = if a.2 < b.0 {
                b.0 - a.2 - 1
            } else if b.2 < a.0 {
                a.0 - b.2 - 1
            } else {
                0
            };
            let limit = ((ah.max(bh) * 0.75).max(8.0).round() as u32).min(40);
            if gap <= limit {
                let ri = find(&mut parent, i);
                let rj = find(&mut parent, j);
                if ri != rj {
                    parent[rj] = ri;
                }
            }
        }
    }

    let mut groups: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }
    let mut lines: Vec<(u32, u32, u32, u32)> = Vec::new();
    for indices in groups.values() {
        // Stray single-pixel highlights near a line must not stretch the box.
        let max_pixels = indices
            .iter()
            .map(|&i| comps[i].4)
            .max()
            .unwrap_or(0);
        let min_pixels = (max_pixels / 10).max(1);
        let (mut x0, mut y0, mut x1, mut y1) =
            (u32::MAX, u32::MAX, 0u32, 0u32);
        let mut total = 0u64;
        for &i in indices {
            let c = comps[i];
            if c.4 < min_pixels {
                continue;
            }
            x0 = x0.min(c.0);
            y0 = y0.min(c.1);
            x1 = x1.max(c.2);
            y1 = y1.max(c.3);
            total += c.4;
        }
        if x0 == u32::MAX {
            continue;
        }
        let bw = x1 - x0 + 1;
        let bh = y1 - y0 + 1;
        if bw >= 4 && bh >= 5 && total >= 8 {
            lines.push((x0, y0, x1, y1));
        }
    }
    lines.sort_by_key(|l| (l.1, l.0));
    lines
}

fn region_is_transparent_layer(img: &image::RgbaImage, region: &ImageTextRegion) -> bool {
    let (w, h) = img.dimensions();
    let (rx0, ry0, rx1, ry1) = region.pixel_rect(w, h);
    let bw = rx1.saturating_sub(rx0);
    let bh = ry1.saturating_sub(ry0);
    if bw == 0 || bh == 0 {
        return false;
    }
    let pad_x = ((bw as f32 * 0.35).max(24.0)).round() as i32;
    let pad_y = ((bh as f32 * 0.5).max(16.0)).round() as i32;
    let ex0 = (rx0 as i32 - pad_x).clamp(0, w as i32 - 1) as u32;
    let ey0 = (ry0 as i32 - pad_y).clamp(0, h as i32 - 1) as u32;
    let ex1 = (rx1 as i32 + pad_x).clamp(1, w as i32) as u32;
    let ey1 = (ry1 as i32 + pad_y).clamp(1, h as i32) as u32;
    if ex1 <= ex0 || ey1 <= ey0 {
        return false;
    }
    let mut transparent = 0u64;
    let mut total = 0u64;
    for y in ey0..ey1 {
        for x in ex0..ex1 {
            total += 1;
            if img.get_pixel(x, y).0[3] < 32 {
                transparent += 1;
            }
        }
    }
    transparent as f64 / total.max(1) as f64 > 0.90
}

#[cfg(test)]
fn match_line_box(
    img_w: u32,
    img_h: u32,
    region: &ImageTextRegion,
    lines: &[(u32, u32, u32, u32)],
) -> Option<(u32, u32, u32, u32)> {
    pick_line_for_px(region.pixel_rect(img_w, img_h), lines)
}

fn pick_line_for_px(
    raw_px: (u32, u32, u32, u32),
    lines: &[(u32, u32, u32, u32)],
) -> Option<(u32, u32, u32, u32)> {
    let (rx0, ry0, rx1, ry1) = raw_px;
    let rw = rx1.saturating_sub(rx0) as i64;
    let rh = ry1.saturating_sub(ry0) as i64;
    if rw <= 0 || rh <= 0 {
        return None;
    }
    let rcx = (rx0 as f32 + rx1 as f32) / 2.0;
    let rcy = (ry0 as f32 + ry1 as f32) / 2.0;
    let raw_area = (rw * rh) as f32;
    let max_h = ((rh as f32) * 3.0).max(60.0);
    let max_w = ((rw as f32) * 4.0).max(220.0);
    let mut best: Option<(f32, (u32, u32, u32, u32))> = None;
    for &(x0, y0, x1, y1) in lines {
        let ox = x1.min(rx1) as i64 - x0.max(rx0) as i64;
        let oy = y1.min(ry1) as i64 - y0.max(ry0) as i64;
        if ox <= 0 || oy <= 0 {
            continue;
        }
        let bw = (x1 - x0 + 1) as f32;
        let bh = (y1 - y0 + 1) as f32;
        if bh > max_h || bw > max_w {
            continue;
        }
        // A snapped line must actually explain a meaningful part of the
        // model's box. This rejects tiny bright highlights inside glyphs and
        // unrelated shiny objects (e.g. a sword) merely overlapping the box.
        if ((ox * oy) as f32) < raw_area * 0.25 {
            continue;
        }
        if bw * bh < raw_area * 0.15 {
            continue;
        }
        let cx = (x0 as f32 + x1 as f32) / 2.0;
        let cy = (y0 as f32 + y1 as f32) / 2.0;
        let dist = ((cx - rcx).powi(2) + (cy - rcy).powi(2)).sqrt();
        if best.map_or(true, |(best_dist, _)| dist < best_dist) {
            best = Some((dist, (x0, y0, x1, y1)));
        }
    }
    best.map(|(_, bbox)| bbox)
}

/// Ask the vision model to OCR a zoomed crop around `region` and map the
/// result back into full-image normalized coordinates.
fn refine_region_with_crop(
    img: &image::RgbaImage,
    region: &ImageTextRegion,
    client: &reqwest::blocking::Client,
    opts: &OcrOptions,
) -> Option<(f32, f32, f32, f32)> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let (rx0, ry0, rx1, ry1) = region.pixel_rect(w, h);
    let bw = rx1.saturating_sub(rx0);
    let bh = ry1.saturating_sub(ry0);
    if bw == 0 || bh == 0 {
        return None;
    }
    let pad_x = ((bw as f32 * 0.6).max(32.0)).round() as i32;
    let pad_y = ((bh as f32 * 0.75).max(24.0)).round() as i32;
    let cx0 = (rx0 as i32 - pad_x).clamp(0, w as i32 - 1) as u32;
    let cy0 = (ry0 as i32 - pad_y).clamp(0, h as i32 - 1) as u32;
    let cx1 = (rx1 as i32 + pad_x).clamp(1, w as i32) as u32;
    let cy1 = (ry1 as i32 + pad_y).clamp(1, h as i32) as u32;
    let cw = cx1.saturating_sub(cx0);
    let ch = cy1.saturating_sub(cy0);
    if cw < 4 || ch < 4 {
        return None;
    }

    // Flatten alpha onto a mid-dark background and upscale small crops so
    // the vision model can read small badge glyphs.
    let mut crop = image::RgbImage::new(cw, ch);
    for y in 0..ch {
        for x in 0..cw {
            let [r, g, b, a] = img.get_pixel(cx0 + x, cy0 + y).0;
            let af = a as u32;
            let blend = |c: u8| ((c as u32 * af + 64 * (255 - af)) / 255) as u8;
            crop.put_pixel(
                x,
                y,
                image::Rgb([blend(r), blend(g), blend(b)]),
            );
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
    let prompt = format!(
        "Extract every visible piece of text from this cropped game UI image ({sw}x{sh} pixels).\n\
         Ignore illustrations, icons, lightning bolts, card art and decorative shapes; report only letters, digits and punctuation.\n\
         Return JSON only (no markdown): {{\"items\":[{{\"text\":\"...\",\"bbox\":[x0,y0,x1,y1]}}]}}\n\
         bbox is a TIGHT box around only the glyphs in normalized 0..1000 coordinates relative to this cropped image (x0,y0 top-left, x1,y1 bottom-right).\n\
         Keep the exact text; do not translate. If there is no text, return {{\"items\":[]}}."
    );
    let content = request_ocr(client, opts, prompt, &png_bytes).ok()?;
    let crop_regions = parse_ocr_answer(&content, sw, sh).ok()?;
    if crop_regions.is_empty() {
        return None;
    }
    let want = normalize_ocr_text(&region.text);
    let chosen = crop_regions
        .iter()
        .position(|r| normalize_ocr_text(&r.text) == want)
        .or_else(|| (crop_regions.len() == 1).then_some(0))?;
    let c = &crop_regions[chosen];
    let x0 = (cx0 as f32 + c.x0 / 1000.0 * cw as f32) / w as f32 * 1000.0;
    let y0 = (cy0 as f32 + c.y0 / 1000.0 * ch as f32) / h as f32 * 1000.0;
    let x1 = (cx0 as f32 + c.x1 / 1000.0 * cw as f32) / w as f32 * 1000.0;
    let y1 = (cy0 as f32 + c.y1 / 1000.0 * ch as f32) / h as f32 * 1000.0;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    // Must still overlap the original approximate box.
    let overlap_x = x1.min(region.x1) - x0.max(region.x0);
    let overlap_y = y1.min(region.y1) - y0.max(region.y0);
    if overlap_x <= 0.5 || overlap_y <= 0.5 {
        return None;
    }
    // Reject wild crop answers that balloon far beyond the rough region.
    let rough_w = region.x1 - region.x0;
    let rough_h = region.y1 - region.y0;
    let new_w = x1 - x0;
    let new_h = y1 - y0;
    if new_w > (rough_w * 1.8).max(rough_w + 60.0)
        || new_h > (rough_h * 1.8).max(rough_h + 40.0)
    {
        return None;
    }
    Some((x0.max(0.0), y0.max(0.0), x1.min(1000.0), y1.min(1000.0)))
}

/// Bounding box of bright/white connected components that intersect the
/// model's approximate box. Keeping whole components preserves glyph edges
/// while ignoring nearby icons or highlights outside the predicted region.
fn bright_text_bbox(
    img: &image::RgbaImage,
    ex0: u32,
    ey0: u32,
    ex1: u32,
    ey1: u32,
    rx0: u32,
    ry0: u32,
    rx1: u32,
    ry1: u32,
    filter_components: bool,
) -> Option<(u32, u32, u32, u32)> {
    let bw = (ex1 - ex0) as usize;
    let bh = (ey1 - ey0) as usize;
    if bw == 0 || bh == 0 {
        return None;
    }
    let mut mask = vec![false; bw * bh];
    let mut all_count = 0u64;
    let mut all = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in ey0..ey1 {
        for x in ex0..ex1 {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a > 128 && r > 210 && g > 210 && b > 210 {
                mask[((y - ey0) as usize) * bw + (x - ex0) as usize] = true;
                all_count += 1;
                all.0 = all.0.min(x);
                all.1 = all.1.min(y);
                all.2 = all.2.max(x);
                all.3 = all.3.max(y);
            }
        }
    }
    if all_count < 20 {
        return None;
    }

    let mut visited = vec![false; bw * bh];
    let mut stack: Vec<usize> = Vec::new();
    let mut selected = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut selected_count = 0u64;
    for sy in 0..bh {
        for sx in 0..bw {
            let start = sy * bw + sx;
            if !mask[start] || visited[start] {
                continue;
            }
            stack.clear();
            stack.push(start);
            visited[start] = true;
            let mut comp = (u32::MAX, u32::MAX, 0u32, 0u32);
            let mut comp_count = 0u64;
            let mut intersects = false;
            while let Some(idx) = stack.pop() {
                let cy = idx / bw;
                let cx = idx % bw;
                let x = ex0 + cx as u32;
                let y = ey0 + cy as u32;
                comp.0 = comp.0.min(x);
                comp.1 = comp.1.min(y);
                comp.2 = comp.2.max(x);
                comp.3 = comp.3.max(y);
                comp_count += 1;
                if x >= rx0 && x < rx1 && y >= ry0 && y < ry1 {
                    intersects = true;
                }
                for (dx, dy) in [
                    (-1i32, 0i32),
                    (1, 0),
                    (0, -1),
                    (0, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (1, 1),
                ] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= bw as i32 || ny >= bh as i32 {
                        continue;
                    }
                    let ni = ny as usize * bw + nx as usize;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                }
            }
            let qualifies = comp_count >= 2 && (!filter_components || intersects);
            if qualifies {
                selected.0 = selected.0.min(comp.0);
                selected.1 = selected.1.min(comp.1);
                selected.2 = selected.2.max(comp.2);
                selected.3 = selected.3.max(comp.3);
                selected_count += comp_count;
            }
        }
    }
    if selected_count >= 20 {
        Some(selected)
    } else {
        Some(all)
    }
}

fn refine_region_box(
    img: &image::RgbaImage,
    region: &ImageTextRegion,
) -> Option<(f32, f32, f32, f32)> {
    let (w, h) = img.dimensions();
    let (rx0, ry0, rx1, ry1) = region.pixel_rect(w, h);
    let bw = rx1.saturating_sub(rx0);
    let bh = ry1.saturating_sub(ry0);
    if bw == 0 || bh == 0 {
        return None;
    }
    let pad_x = ((bw as f32 * 0.35).max(24.0)).round() as i32;
    let pad_y = ((bh as f32 * 0.5).max(16.0)).round() as i32;
    let wi = w as i32;
    let hi = h as i32;
    let ex0 = (rx0 as i32 - pad_x).clamp(0, wi - 1) as u32;
    let ey0 = (ry0 as i32 - pad_y).clamp(0, hi - 1) as u32;
    let ex1 = (rx1 as i32 + pad_x).clamp(1, wi) as u32;
    let ey1 = (ry1 as i32 + pad_y).clamp(1, hi) as u32;
    if ex1 <= ex0 || ey1 <= ey0 {
        return None;
    }

    let total = ((ex1 - ex0) as u64) * ((ey1 - ey0) as u64);
    let mut transparent = 0u64;
    let mut opaque_count = 0u64;
    let mut opaque = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in ey0..ey1 {
        for x in ex0..ex1 {
            let a = img.get_pixel(x, y).0[3];
            if a < 32 {
                transparent += 1;
            }
            if a > 32 {
                opaque_count += 1;
                opaque.0 = opaque.0.min(x);
                opaque.1 = opaque.1.min(y);
                opaque.2 = opaque.2.max(x);
                opaque.3 = opaque.3.max(y);
            }
        }
    }

    let transparent_fraction = transparent as f64 / total.max(1) as f64;
    let (bx0, by0, bx1, by1) = if transparent_fraction > 0.90 && opaque_count >= 4 {
        opaque
    } else if let Some(bbox) =
        bright_text_bbox(
            img,
            ex0,
            ey0,
            ex1,
            ey1,
            rx0,
            ry0,
            rx1,
            ry1,
            !is_badge_like_text(&region.text),
        )
    {
        bbox
    } else {
        return None;
    };
    if bx1 < bx0 || by1 < by0 {
        return None;
    }
    let rw = (bx1 - bx0 + 1) as f32;
    let rh = (by1 - by0 + 1) as f32;
    if rw > bw as f32 * 3.0 + 60.0 || rh > bh as f32 * 3.0 + 40.0 {
        return None;
    }
    // Require the refined box to overlap the model's box so a nearby bright
    // object cannot steal the region.
    let overlap_x = (bx1.min(rx1) as i32 - bx0.max(rx0) as i32) + 1;
    let overlap_y = (by1.min(ry1) as i32 - by0.max(ry0) as i32) + 1;
    if overlap_x <= 1 || overlap_y <= 1 {
        return None;
    }
    Some((
        bx0 as f32 * 1000.0 / w as f32,
        by0 as f32 * 1000.0 / h as f32,
        (bx1 + 1) as f32 * 1000.0 / w as f32,
        (by1 + 1) as f32 * 1000.0 / h as f32,
    ))
}

fn clean_ocr_json(content: &str) -> String {
    let mut text = content.trim().to_string();
    if text.starts_with("```") {
        if let Some(nl) = text.find('\n') {
            text = text[nl + 1..].trim_start().to_string();
        } else {
            text = text
                .trim_start_matches('`')
                .trim_start_matches("json")
                .trim()
                .to_string();
        }
    }
    if let Some(stripped) = text.trim_end().strip_suffix("```") {
        text = stripped.trim_end().to_string();
    }
    if let Some(pos) = text.find(|c| c == '{' || c == '[') {
        text = text[pos..].to_string();
    }
    text
}

/// Parse JSON even when the model omits closing brackets/braces or wraps the
/// answer in prose/fences. Returns the original serde error if repair fails.
fn parse_ocr_json(content: &str) -> std::result::Result<serde_json::Value, serde_json::Error> {
    let candidate = clean_ocr_json(content);
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&candidate) {
        return Ok(v);
    }

    // Find the end of the first complete JSON value if there is trailing text.
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escape = false;
    let mut root_end: Option<usize> = None;
    for (i, ch) in candidate.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => stack.push('}'),
            '[' => stack.push(']'),
            '}' | ']' => {
                let _ = stack.pop();
                if stack.is_empty() {
                    root_end = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    if let Some(end) = root_end {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&candidate[..end]) {
            return Ok(v);
        }
    }

    // Truncated/missing final closers: balance brackets outside strings and
    // append the missing closers, dropping a dangling trailing comma.
    let mut repaired = candidate.trim_end().to_string();
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escape = false;
    for ch in repaired.chars() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => stack.push('}'),
            '[' => stack.push(']'),
            '}' | ']' => {
                let _ = stack.pop();
            }
            _ => {}
        }
    }
    if in_string {
        return serde_json::from_str::<serde_json::Value>(&candidate);
    }
    while repaired.ends_with(',') || repaired.ends_with(char::is_whitespace) {
        let trimmed = repaired.trim_end();
        let next = trimmed.strip_suffix(',').unwrap_or(trimmed).to_string();
        if next.len() == repaired.len() {
            break;
        }
        repaired = next;
    }
    for closer in stack.into_iter().rev() {
        repaired.push(closer);
    }
    serde_json::from_str::<serde_json::Value>(&repaired)
}

fn collect_bbox_numbers(value: &serde_json::Value, out: &mut Vec<f64>) {
    match value {
        serde_json::Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                out.push(f);
            }
        }
        serde_json::Value::String(s) => {
            if let Ok(f) = s.trim().parse::<f64>() {
                out.push(f);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_bbox_numbers(item, out);
            }
        }
        _ => {}
    }
}

/// Parse the model's JSON answer into normalized text regions. Accepts raw
/// JSON or JSON wrapped in markdown fences, tolerates missing closing
/// braces/brackets, nested bbox arrays, and pixel coordinates.
pub fn parse_ocr_answer(
    content: &str,
    width: u32,
    height: u32,
) -> Result<Vec<ImageTextRegion>> {
    let value: serde_json::Value = parse_ocr_json(content).map_err(|e| {
        let preview: String = content.chars().take(300).collect();
        anyhow!(
            "could not parse OCR answer: {e} — got: {}",
            preview.replace('\n', " ")
        )
    })?;
    let items = value
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array())
        .cloned()
        .unwrap_or_default();

    let mut regions = Vec::new();
    for item in items {
        let text = item
            .get("text")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if text.is_empty() {
            continue;
        }
        let mut numbers: Vec<f64> = Vec::new();
        if let Some(bbox) = item.get("bbox") {
            collect_bbox_numbers(bbox, &mut numbers);
        }
        if numbers.len() < 4 {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) =
            (numbers[0], numbers[1], numbers[2], numbers[3]);
        // Some vision models return image pixels despite the normalized
        // coordinate prompt.
        if numbers.iter().any(|&n| n > 1000.5) && width > 0 && height > 0 {
            x0 = x0 / width as f64 * 1000.0;
            x1 = x1 / width as f64 * 1000.0;
            y0 = y0 / height as f64 * 1000.0;
            y1 = y1 / height as f64 * 1000.0;
        }
        let x0 = x0.clamp(0.0, 1000.0) as f32;
        let y0 = y0.clamp(0.0, 1000.0) as f32;
        let x1 = x1.clamp(0.0, 1000.0) as f32;
        let y1 = y1.clamp(0.0, 1000.0) as f32;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let color_field = |keys: &[&str]| -> Option<String> {
            let raw = keys
                .iter()
                .find_map(|key| item.get(*key).and_then(|v| v.as_str()))?
                .trim();
            let raw = raw.strip_prefix('#').unwrap_or(raw);
            let expanded;
            let hex = if raw.len() == 3 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
                expanded = raw.chars().flat_map(|c| [c, c]).collect::<String>();
                expanded.as_str()
            } else {
                raw
            };
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                Some(format!("#{}", hex.to_ascii_lowercase()))
            } else {
                None
            }
        };
        let ai_rotation = ["rotation", "angle", "tilt", "rotate"]
            .iter()
            .find_map(|key| item.get(*key))
            .and_then(|v| {
                v.as_f64().or_else(|| {
                    v.as_str().and_then(|raw| {
                        raw.trim()
                            .trim_end_matches('°')
                            .trim()
                            .parse::<f64>()
                            .ok()
                    })
                })
            })
            .filter(|v| v.is_finite())
            .map(|v| {
                let deg = v.clamp(-180.0, 180.0) as f32;
                if deg.abs() < 0.05 {
                    0.0
                } else {
                    deg
                }
            });
        regions.push(ImageTextRegion {
            text: text.to_string(),
            x0,
            y0,
            x1,
            y1,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: color_field(&["fill", "fill_color", "inner", "inner_color"]),
            ai_outline_color: color_field(&["outline", "outline_color", "outer", "outer_color"]),
            rotation: None,
            ai_rotation,
                    wrap: false,
                    font_size: None,
        });
    }
    regions.sort_by(|a, b| {
        a.y0.partial_cmp(&b.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.x0.partial_cmp(&b.x0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    Ok(regions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_refine(img: &image::RgbaImage, mut region: ImageTextRegion) -> ImageTextRegion {
        if let Some((x0, y0, x1, y1)) = refine_region_box(img, &region) {
            region.x0 = x0;
            region.y0 = y0;
            region.x1 = x1;
            region.y1 = y1;
        }
        region
    }

    #[test]
    fn parses_fenced_answer_and_sorts_by_position() {
        let answer = "```json\n{\"items\":[\
            {\"text\":\"1000\",\"bbox\":[247,688,283,705]},\
            {\"text\":\"SR\",\"bbox\":[234,456,278,490]},\
            {\"text\":\"サンダー\",\"bbox\":[231,595,281,616]}\
        ]}\n```";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        let texts: Vec<&str> = regions.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["SR", "サンダー", "1000"]);
        assert_eq!(regions[1].pixel_rect(1157, 874), (267, 520, 325, 538));
    }

    #[test]
    fn parses_empty_and_scales_pixel_coordinates() {
        assert!(parse_ocr_answer("{\"items\":[]}", 100, 100)
            .unwrap()
            .is_empty());

        let answer = "{\"items\":[{\"text\":\"label\",\"bbox\":[1100,500,1150,550]}]}";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        assert_eq!(regions.len(), 1);
        assert!((regions[0].x0 - 950.73).abs() < 0.5);
        assert!((regions[0].y0 - 572.08).abs() < 0.5);
    }

    #[test]
    fn parses_optional_ai_color_hints() {
        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"fill\":\"#AbC\",\"outline\":\"#112233\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#aabbcc"));
        assert_eq!(regions[0].ai_outline_color.as_deref(), Some("#112233"));
        assert!(regions[0].fill_color.is_none());
        assert!(regions[0].outline_color.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"inner\":\"#fff\",\"outer\":\"\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#ffffff"));
        assert!(regions[0].ai_outline_color.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"rotation\":\"-12.5°\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_rotation, Some(-12.5));
        assert!(regions[0].rotation.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"angle\":200}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_rotation, Some(180.0));
    }

    #[test]
    fn drops_tiny_region_contained_in_larger_line() {
        let mk = |text: &str, x0: f32, y0: f32, x1: f32, y1: f32| ImageTextRegion {
            text: text.into(),
            x0,
            y0,
            x1,
            y1,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        };
        let mut regions = vec![
            mk("オークの", 395.0, 218.0, 604.0, 337.0),
            mk("Ore no", 504.0, 297.0, 538.0, 310.0),
            mk("ダンジョン経営", 279.0, 334.0, 735.0, 460.0),
        ];
        drop_contained_duplicates(&mut regions);
        let texts: Vec<&str> = regions.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["オークの", "ダンジョン経営"]);
    }

    #[test]
    fn parses_missing_closing_brace_and_nested_bbox() {
        let answer = "```json\n{\n  \"items\": [\n    {\n      \"text\": \"サンダー\",\n      \"bbox\": [\n        [218,596,274,613]\n      ],\n      \"fill\": \"#ffffff\",\n      \"outline\": \"#000000\"\n    }\n  ]\n```";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "サンダー");
        assert_eq!(regions[0].pixel_rect(1157, 874), (252, 521, 317, 536));
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#ffffff"));
        assert_eq!(regions[0].ai_outline_color.as_deref(), Some("#000000"));
    }

    #[test]
    fn skips_invalid_items() {
        let answer = "{\"items\":[{\"text\":\"\",\"bbox\":[0,0,10,10]},{\"text\":\"ok\",\"bbox\":[0,0]},{\"text\":\"good\",\"bbox\":[10,20,30,40]}]}";
        let regions = parse_ocr_answer(answer, 0, 0).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "good");
    }

    #[test]
    fn refines_boxes_to_light_text_pixels() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([80, 40, 40, 255]));
        for y in 40..56 {
            for x in 80..131 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let mut regions = vec![ImageTextRegion {
            text: "hello".into(),
            x0: 300.0,
            y0: 300.0,
            x1: 800.0,
            y1: 700.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        }];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined.pixel_rect(200, 100), (80, 40, 131, 56));
    }

    #[test]
    fn refines_boxes_on_transparent_text_layers() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([0, 0, 0, 0]));
        for y in 20..36 {
            for x in 50..101 {
                img.put_pixel(x, y, image::Rgba([60, 60, 60, 255]));
            }
        }
        let mut regions = vec![ImageTextRegion {
            text: "ダイアログ".into(),
            x0: 200.0,
            y0: 100.0,
            x1: 600.0,
            y1: 500.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        }];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined.pixel_rect(200, 100), (50, 20, 101, 36));
    }

    #[test]
    fn keeps_original_box_when_no_text_pixels_match() {
        let img = image::RgbaImage::from_pixel(200, 100, image::Rgba([120, 80, 60, 255]));
        let original = ImageTextRegion {
            text: "x".into(),
            x0: 100.0,
            y0: 100.0,
            x1: 200.0,
            y1: 200.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        };
        let mut regions = vec![original.clone()];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined, original);
    }

    #[test]
    fn detects_whole_text_line_even_when_region_is_partial() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([20, 20, 20, 255]));
        for y in 30..45 {
            for x in (60..70).chain(75..95).chain(100..141) {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let lines = detect_text_lines(&img, false);
        assert!(lines.contains(&(60, 30, 140, 44)), "lines={lines:?}");
        // Model box only covers the first glyph and starts too far left.
        let region = ImageTextRegion {
            text: "hello".into(),
            x0: 280.0,
            y0: 280.0,
            x1: 370.0,
            y1: 500.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        };
        let matched = match_line_box(200, 100, &region, &lines).unwrap();
        assert_eq!(matched, (60, 30, 140, 44));
    }

    #[test]
    fn masks_hidden_regions_and_filters_results() {
        let mut img = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 100, 50, 255]));
        let mask = ImageMaskRegion {
            x0: 200.0,
            y0: 200.0,
            x1: 400.0,
            y1: 400.0,
            name: String::new(),
        };
        apply_exclude_masks(&mut img, std::slice::from_ref(&mask));
        assert_eq!(img.get_pixel(25, 25).0, [96, 96, 96, 255]);
        assert_eq!(img.get_pixel(10, 10).0, [200, 100, 50, 255]);
        let inside = ImageTextRegion {
            text: "x".into(),
            x0: 220.0,
            y0: 220.0,
            x1: 320.0,
            y1: 320.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        };
        let outside = ImageTextRegion {
            text: "y".into(),
            x0: 500.0,
            y0: 500.0,
            x1: 600.0,
            y1: 600.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
        };
        assert!(region_covered_by_mask(&inside, &mask));
        assert!(!region_covered_by_mask(&outside, &mask));
    }

    #[test]
    fn detects_badge_like_text() {
        assert!(is_badge_like_text("N"));
        assert!(is_badge_like_text("SR"));
        assert!(is_badge_like_text("SSR+"));
        assert!(!is_badge_like_text("1000"));
        assert!(!is_badge_like_text("ツリーガード"));
        assert_eq!(normalize_ocr_text(" S R "), "sr");
    }

    #[test]
    fn image_text_region_wrap_and_font_size_roundtrip() {
        let base: ImageTextRegion = serde_json::from_str(
            r#"{"text":"Mina's Secret Base","x0":0,"y0":0,"x1":100,"y1":100}"#,
        )
        .unwrap();
        assert!(!base.wrap);
        assert!(base.font_size.is_none());
        let plain = serde_json::to_string(&base).unwrap();
        assert!(!plain.contains("\"wrap\""));
        assert!(!plain.contains("font_size"));
        let mut styled = base.clone();
        styled.wrap = true;
        styled.font_size = Some(12.5);
        let encoded = serde_json::to_string(&styled).unwrap();
        assert!(encoded.contains("\"wrap\":true"));
        assert!(encoded.contains("\"font_size\":12.5"));
        let decoded: ImageTextRegion = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.wrap);
        assert_eq!(decoded.font_size, Some(12.5));
    }
}
