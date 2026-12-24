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

