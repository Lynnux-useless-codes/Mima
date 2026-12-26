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
            alignment: None,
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

