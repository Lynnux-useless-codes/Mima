fn infer_style_opaque(
    img: &image::RgbaImage,
    rect: (u32, u32, u32, u32),
    ai_fill: Option<[u8; 4]>,
    ai_outline: Option<[u8; 4]>,
) -> TextStyle {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let avg = |sum: [u64; 3], n: u64| -> [u8; 3] {
        if n == 0 {
            [0, 0, 0]
        } else {
            [
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
            ]
        }
    };
    // Opaque background: estimate the background color from a ring outside
    // an expanded glyph box, then segment glyph pixels by contrast from it.
    let style_rect = (
        (x0 as i32 - 4).clamp(0, w as i32 - 1) as u32,
        (y0 as i32 - 4).clamp(0, h as i32 - 1) as u32,
        (x1 as i32 + 4).clamp(1, w as i32) as u32,
        (y1 as i32 + 4).clamp(1, h as i32) as u32,
    );
    let bg = average_ring(img, style_rect);
    let dist_bg = |r: u8, g: u8, b: u8| -> f32 {
        let dr = r as f32 - bg[0] as f32;
        let dg = g as f32 - bg[1] as f32;
        let db = b as f32 - bg[2] as f32;
        (dr * dr + dg * dg + db * db).sqrt()
    };
    let (sx0, sy0, sx1, sy1) = style_rect;
    let sw = sx1.saturating_sub(sx0) as usize;
    let sh = sy1.saturating_sub(sy0) as usize;
    if sw == 0 || sh == 0 {
        return TextStyle {
            fill: [255, 255, 255, 255],
            outline: None,
        };
    }
    let mut mask = vec![false; sw * sh];
    let mut mask_count = 0u64;
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a < 128 {
                continue;
            }
            if dist_bg(r, g, b) > 65.0 {
                mask[(y - sy0) as usize * sw + (x - sx0) as usize] = true;
                mask_count += 1;
            }
        }
    }
    if mask_count == 0 {
        if let Some(fill) = ai_fill {
            return TextStyle {
                fill,
                outline: ai_outline,
            };
        }
        let mut sum = [0u64; 3];
        let mut n = 0u64;
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                if a < 128 {
                    continue;
                }
                sum[0] += r as u64;
                sum[1] += g as u64;
                sum[2] += b as u64;
                n += 1;
            }
        }
        let f = if n > 0 { avg(sum, n) } else { [45, 45, 45] };
        return TextStyle {
            fill: [f[0], f[1], f[2], 255],
            outline: None,
        };
    }

    // Flood-fill background from the borders of the style rect. Internal
    // seams between glyph fill and outline can accidentally look close to the
    // background color, but they are enclosed by text and not exterior.
    let mut exterior = vec![false; sw * sh];
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    let add_exterior = |x: usize, y: usize, exterior: &mut Vec<bool>, queue: &mut VecDeque<(usize, usize)>| {
        let idx = y * sw + x;
        if !mask[idx] && !exterior[idx] {
            exterior[idx] = true;
            queue.push_back((x, y));
        }
    };
    for x in 0..sw {
        add_exterior(x, 0, &mut exterior, &mut queue);
        add_exterior(x, sh - 1, &mut exterior, &mut queue);
    }
    for y in 0..sh {
        add_exterior(0, y, &mut exterior, &mut queue);
        add_exterior(sw - 1, y, &mut exterior, &mut queue);
    }
    while let Some((x, y)) = queue.pop_front() {
        if x > 0 {
            add_exterior(x - 1, y, &mut exterior, &mut queue);
        }
        if x + 1 < sw {
            add_exterior(x + 1, y, &mut exterior, &mut queue);
        }
        if y > 0 {
            add_exterior(x, y - 1, &mut exterior, &mut queue);
        }
        if y + 1 < sh {
            add_exterior(x, y + 1, &mut exterior, &mut queue);
        }
    }

    // Distance of each cell from the exterior background. Outline pixels are
    // a shell close to the exterior; fill pixels sit deeper inside glyphs.
    let mut depth = vec![-1i32; sw * sh];
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    for y in 0..sh {
        for x in 0..sw {
            let idx = y * sw + x;
            if exterior[idx] {
                depth[idx] = 0;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let next_depth = depth[y * sw + x] + 1;
        for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= sw as i32 || ny >= sh as i32 {
                continue;
            }
            let idx = ny as usize * sw + nx as usize;
            if depth[idx] < 0 {
                depth[idx] = next_depth;
                queue.push_back((nx as usize, ny as usize));
            }
        }
    }

    // Find dominant pure color peaks among masked text pixels.
    let mut bins: HashMap<(u8, u8, u8), ([u64; 3], u64)> = HashMap::new();
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            let entry = bins.entry((r / 16, g / 16, b / 16)).or_insert(([0; 3], 0));
            entry.0[0] += r as u64;
            entry.0[1] += g as u64;
            entry.0[2] += b as u64;
            entry.1 += 1;
        }
    }
    let mut bin_list: Vec<([f32; 3], u64)> = bins
        .into_values()
        .filter(|(_, n)| *n >= 2)
        .map(|(sum, n)| {
            (
                [
                    sum[0] as f32 / n as f32,
                    sum[1] as f32 / n as f32,
                    sum[2] as f32 / n as f32,
                ],
                n,
            )
        })
        .collect();
    bin_list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut seeds: Vec<[f32; 3]> = Vec::new();
    for (col, _) in bin_list {
        if seeds.iter().all(|s| color_dist(col, *s) > 55.0) {
            seeds.push(col);
            if seeds.len() >= 4 {
                break;
            }
        }
    }

    let mut acc: Vec<([f64; 3], u64, f64)> = vec![([0.0; 3], 0, 0.0); seeds.len()];
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            let col = [r as f32, g as f32, b as f32];
            let mut best = usize::MAX;
            let mut best_dist = f32::INFINITY;
            for (i, seed) in seeds.iter().enumerate() {
                let d = color_dist(col, *seed);
                if d < best_dist {
                    best_dist = d;
                    best = i;
                }
            }
            if best != usize::MAX && best_dist <= 70.0 {
                acc[best].0[0] += r as f64;
                acc[best].0[1] += g as f64;
                acc[best].0[2] += b as f64;
                acc[best].1 += 1;
                acc[best].2 += depth[idx].max(0) as f64;
            }
        }
    }
    let min_cluster = 4u64.max(mask_count / 60);
    let mut clusters: Vec<([f32; 3], u64, f32)> = acc
        .into_iter()
        .filter(|(_, n, _)| *n >= min_cluster)
        .map(|(sum, n, depth_sum)| {
            (
                [
                    (sum[0] / n as f64) as f32,
                    (sum[1] / n as f64) as f32,
                    (sum[2] / n as f64) as f32,
                ],
                n,
                (depth_sum / n as f64) as f32,
            )
        })
        .collect();
    clusters.sort_by_key(|(_, n, _)| std::cmp::Reverse(*n));

    // Keep pure text colors; discard anti-aliased blend clusters that sit on
    // the segment between a pure color and the background (or two pure colors).
    let bg_f = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
    let mut pure: Vec<([f32; 3], u64, f32)> = Vec::new();
    for cand in clusters {
        let mut is_blend = pure
            .iter()
            .any(|(p, _, _)| near_segment(cand.0, *p, bg_f));
        if !is_blend {
            'pairs: for i in 0..pure.len() {
                for j in (i + 1)..pure.len() {
                    if near_segment(cand.0, pure[i].0, pure[j].0) {
                        is_blend = true;
                        break 'pairs;
                    }
                }
            }
        }
        if !is_blend {
            pure.push(cand);
            if pure.len() >= 3 {
                break;
            }
        }
    }

    let to_rgba = |c: [f32; 3]| -> [u8; 4] {
        [
            c[0].round().clamp(0.0, 255.0) as u8,
            c[1].round().clamp(0.0, 255.0) as u8,
            c[2].round().clamp(0.0, 255.0) as u8,
            255,
        ]
    };

    if pure.len() >= 2 {
        let mut outline_idx = 0usize;
        for i in 1..pure.len() {
            if pure[i].2 < pure[outline_idx].2 {
                outline_idx = i;
            }
        }
        let mut fill_idx = if outline_idx == 0 { 1 } else { 0 };
        for i in 0..pure.len() {
            if i != outline_idx && pure[i].1 > pure[fill_idx].1 {
                fill_idx = i;
            }
        }
        let fill = pure[fill_idx];
        let outline = pure[outline_idx];
        if color_dist(fill.0, outline.0) > 45.0 && fill.2 > outline.2 + 0.5 {
            return TextStyle {
                fill: to_rgba(fill.0),
                outline: Some(to_rgba(outline.0)),
            };
        }
        return TextStyle {
            fill: to_rgba(fill.0),
            outline: None,
        };
    }
    if pure.len() == 1 {
        return TextStyle {
            fill: to_rgba(pure[0].0),
            outline: None,
        };
    }

    // No stable color clusters: fall back to the AI hint, then to the
    // strongest mask color or the raw box average.
    if let Some(fill) = ai_fill {
        return TextStyle {
            fill,
            outline: ai_outline,
        };
    }
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    let mut max_dist = 0.0f32;
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if mask[idx] {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                let _ = a;
                max_dist = max_dist.max(dist_bg(r, g, b));
            }
        }
    }
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            if dist_bg(r, g, b) >= max_dist * 0.90 {
                sum[0] += r as u64;
                sum[1] += g as u64;
                sum[2] += b as u64;
                n += 1;
            }
        }
    }
    let f = if n > 0 { avg(sum, n) } else { [45, 45, 45] };
    TextStyle {
        fill: [f[0], f[1], f[2], 255],
        outline: None,
    }
}
