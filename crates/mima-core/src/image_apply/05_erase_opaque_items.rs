fn erase_opaque_items(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    items: &[&Prepared],
) {
    let (w, h) = out.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let wi = w as usize;
    let hi = h as usize;
    let mut mask_global = vec![false; wi * hi];
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    let mut fallback_rects: Vec<(u32, u32, u32, u32)> = Vec::new();

    for item in items {
        let (px0, py0, px1, py1) = item.padded;
        let box_h = item.rect.3.saturating_sub(item.rect.1).max(1) as f32;
        let expand = ((box_h * 0.08).round() as i32).clamp(2, 12);
        let rad = ((box_h * 0.14).round() as i32).clamp(2, 18);
        let ex0 = (px0 as i32 - expand).clamp(0, w as i32 - 1) as u32;
        let ey0 = (py0 as i32 - expand).clamp(0, h as i32 - 1) as u32;
        let ex1 = (px1 as i32 + expand).clamp(1, w as i32) as u32;
        let ey1 = (py1 as i32 + expand).clamp(1, h as i32) as u32;
        if ex1 <= ex0 || ey1 <= ey0 {
            fallback_rects.push(item.padded);
            continue;
        }

        // Colors that represent the original glyph fill/outline. Explicit
        // overrides win, then vision hints, then inferred pixel colors.
        let mut colors: Vec<[u8; 3]> = Vec::new();
        let fill = item
            .region
            .fill_color
            .as_deref()
            .and_then(parse_hex_color)
            .or_else(|| {
                item.region
                    .ai_fill_color
                    .as_deref()
                    .and_then(parse_hex_color)
            })
            .unwrap_or(item.style.fill);
        colors.push([fill[0], fill[1], fill[2]]);
        match item.region.outline_color.as_deref() {
            Some(spec) if spec.trim().eq_ignore_ascii_case("none") => {}
            Some(spec) => {
                if let Some(c) = parse_hex_color(spec) {
                    colors.push([c[0], c[1], c[2]]);
                }
            }
            None => {
                if let Some(c) = item
                    .region
                    .ai_outline_color
                    .as_deref()
                    .and_then(parse_hex_color)
                {
                    colors.push([c[0], c[1], c[2]]);
                } else if let Some(c) = item.style.outline {
                    colors.push([c[0], c[1], c[2]]);
                }
            }
        }

        let ew = (ex1 - ex0) as usize;
        let eh = (ey1 - ey0) as usize;
        let mut seed = vec![false; ew * eh];
        let mut seed_count = 0u64;
        let thresh = 100i32 * 100;
        for gy in ey0..ey1 {
            for gx in ex0..ex1 {
                let [r, g, b, a] = base.get_pixel(gx, gy).0;
                if a < 4 {
                    continue;
                }
                let matched = colors.iter().any(|c| {
                    let dr = r as i32 - c[0] as i32;
                    let dg = g as i32 - c[1] as i32;
                    let db = b as i32 - c[2] as i32;
                    dr * dr + dg * dg + db * db <= thresh
                });
                if matched {
                    let idx = (gy - ey0) as usize * ew + (gx - ex0) as usize;
                    seed[idx] = true;
                    seed_count += 1;
                }
            }
        }
        if seed_count == 0 {
            fallback_rects.push(item.padded);
            continue;
        }

        // Separable box dilation around matched glyph pixels so antialiasing,
        // gradients and the black outline are covered too.
        let mut hrow = vec![false; ew * eh];
        for y in 0..eh {
            let row = y * ew;
            let mut count = 0i32;
            for x in 0..=rad.min(ew as i32 - 1) {
                count += seed[row + x as usize] as i32;
            }
            for x in 0..ew {
                if x > 0 {
                    let add = x as i32 + rad;
                    if add >= 0 && (add as usize) < ew {
                        count += seed[row + add as usize] as i32;
                    }
                    let rem = x as i32 - rad - 1;
                    if rem >= 0 && (rem as usize) < ew {
                        count -= seed[row + rem as usize] as i32;
                    }
                }
                hrow[row + x] = count > 0;
            }
        }
        let mut mg = vec![false; ew * eh];
        let mut covered = 0u64;
        for x in 0..ew {
            let mut count = 0i32;
            for y in 0..=rad.min(eh as i32 - 1) {
                count += hrow[y as usize * ew + x] as i32;
            }
            for y in 0..eh {
                if y > 0 {
                    let add = y as i32 + rad;
                    if add >= 0 && (add as usize) < eh {
                        count += hrow[add as usize * ew + x] as i32;
                    }
                    let rem = y as i32 - rad - 1;
                    if rem >= 0 && (rem as usize) < eh {
                        count -= hrow[rem as usize * ew + x] as i32;
                    }
                }
                let idx = y * ew + x;
                if count > 0 {
                    mg[idx] = true;
                    covered += 1;
                }
            }
        }
        let area = (ew * eh) as f32;
        if covered == 0 || covered as f32 / area > 0.92 {
            fallback_rects.push(item.padded);
            continue;
        }
        for y in 0..eh {
            for x in 0..ew {
                if mg[y * ew + x] {
                    mask_global[(ey0 + y as u32) as usize * wi + (ex0 + x as u32) as usize] =
                        true;
                }
            }
        }
        bounds = Some(match bounds {
            Some((bx0, by0, bx1, by1)) => {
                (bx0.min(ex0), by0.min(ey0), bx1.max(ex1), by1.max(ey1))
            }
            None => (ex0, ey0, ex1, ey1),
        });
    }

    for rect in fallback_rects {
        fill_opaque_rect_gradient(out, base, rect);
    }

    let Some((bx0, by0, bx1, by1)) = bounds else {
        return;
    };
    // Include a small known border around the mask for interpolation/diffusion.
    let margin = 2i32;
    let mx0 = (bx0 as i32 - margin).clamp(0, w as i32 - 1) as u32;
    let my0 = (by0 as i32 - margin).clamp(0, h as i32 - 1) as u32;
    let mx1 = (bx1 as i32 + margin).clamp(1, w as i32) as u32;
    let my1 = (by1 as i32 + margin).clamp(1, h as i32) as u32;
    let cw = (mx1 - mx0) as usize;
    let ch = (my1 - my0) as usize;
    if cw == 0 || ch == 0 {
        return;
    }
    let mut lm = vec![false; cw * ch];
    let mut pix = vec![[0.0f32; 4]; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let gx = mx0 + x as u32;
            let gy = my0 + y as u32;
            let p = base.get_pixel(gx, gy).0;
            pix[y * cw + x] = [
                p[0] as f32,
                p[1] as f32,
                p[2] as f32,
                p[3] as f32,
            ];
            lm[y * cw + x] = mask_global[gy as usize * wi + gx as usize];
        }
    }
    let idxs: Vec<usize> = lm
        .iter()
        .enumerate()
        .filter(|(_, m)| **m)
        .map(|(i, _)| i)
        .collect();
    if idxs.is_empty() {
        return;
    }

    // Initial fill: linear interpolation across each masked run, horizontally
    // and vertically, averaged together. Includes alpha so translucent layers
    // keep their opacity.
    let mut hbuf = vec![[0.0f32; 4]; cw * ch];
    for y in 0..ch {
        let row = y * cw;
        let mut x = 0;
        while x < cw {
            if !lm[row + x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < cw && lm[row + x] {
                x += 1;
            }
            let end = x;
            let left = (start > 0).then(|| pix[row + start - 1]);
            let right = (end < cw).then(|| pix[row + end]);
            let denom = (end - start + 1) as f32;
            for xx in start..end {
                let t = (xx - start + 1) as f32 / denom;
                hbuf[row + xx] = match (left, right) {
                    (Some(l), Some(r)) => [
                        l[0] + (r[0] - l[0]) * t,
                        l[1] + (r[1] - l[1]) * t,
                        l[2] + (r[2] - l[2]) * t,
                        l[3] + (r[3] - l[3]) * t,
                    ],
                    (Some(l), None) => l,
                    (None, Some(r)) => r,
                    (None, None) => [96.0, 96.0, 96.0, 255.0],
                };
            }
        }
    }
    let mut vbuf = vec![[0.0f32; 4]; cw * ch];
    for x in 0..cw {
        let mut y = 0;
        while y < ch {
            if !lm[y * cw + x] {
                y += 1;
                continue;
            }
            let start = y;
            while y < ch && lm[y * cw + x] {
                y += 1;
            }
            let end = y;
            let up = (start > 0).then(|| pix[(start - 1) * cw + x]);
            let down = (end < ch).then(|| pix[end * cw + x]);
            let denom = (end - start + 1) as f32;
            for yy in start..end {
                let t = (yy - start + 1) as f32 / denom;
                vbuf[yy * cw + x] = match (up, down) {
                    (Some(u), Some(d)) => [
                        u[0] + (d[0] - u[0]) * t,
                        u[1] + (d[1] - u[1]) * t,
                        u[2] + (d[2] - u[2]) * t,
                        u[3] + (d[3] - u[3]) * t,
                    ],
                    (Some(u), None) => u,
                    (None, Some(d)) => d,
                    (None, None) => [96.0, 96.0, 96.0, 255.0],
                };
            }
        }
    }
    for &i in &idxs {
        let hv = hbuf[i];
        let vv = vbuf[i];
        pix[i] = [
            (hv[0] + vv[0]) * 0.5,
            (hv[1] + vv[1]) * 0.5,
            (hv[2] + vv[2]) * 0.5,
            (hv[3] + vv[3]) * 0.5,
        ];
    }

    // Smooth the glyph holes while keeping the surrounding untouched pixels.
    for _ in 0..100 {
        for &i in &idxs {
            let x = i % cw;
            let y = i / cw;
            let mut sum = [0.0f32; 4];
            let mut n = 0.0f32;
            if x > 0 {
                let p = pix[i - 1];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if x + 1 < cw {
                let p = pix[i + 1];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if y > 0 {
                let p = pix[i - cw];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if y + 1 < ch {
                let p = pix[i + cw];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if n > 0.0 {
                pix[i] = [
                    sum[0] / n,
                    sum[1] / n,
                    sum[2] / n,
                    sum[3] / n,
                ];
            }
        }
    }

    for &i in &idxs {
        let gx = mx0 + (i % cw) as u32;
        let gy = my0 + (i / cw) as u32;
        let p = pix[i];
        *out.get_pixel_mut(gx, gy) = image::Rgba([
            p[0].round().clamp(0.0, 255.0) as u8,
            p[1].round().clamp(0.0, 255.0) as u8,
            p[2].round().clamp(0.0, 255.0) as u8,
            p[3].round().clamp(0.0, 255.0) as u8,
        ]);
    }
}

