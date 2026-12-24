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

