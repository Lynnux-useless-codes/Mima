fn load_font_file(
    path: &Path,
    face_index: Option<u32>,
    weight: Option<f32>,
) -> Option<LoadedFont> {
    let raw = std::fs::read(path).ok()?;
    let data = crate::wrap::decode_font(raw)?;
    let face_index = face_index.unwrap_or(0);
    if FontFace::new(&data, face_index, None).is_none() {
        return None;
    }
    Some(LoadedFont {
        data,
        face_index,
        weight,
    })
}

fn font_supports_cjk(font: &LoadedFont) -> bool {
    let Some(face) = FontFace::new(&font.data, font.face_index, None) else {
        return false;
    };
    ['日', '本', '語', 'あ', 'ア', '漢']
        .iter()
        .all(|ch| face.glyph_index(*ch).is_some())
}

fn load_named_game_font(root: &Path, name: &str) -> Option<LoadedFont> {
    let raw = if crate::renpy::split_archive_path(name).is_some() {
        crate::renpy::read_archive_entry_bytes(root, name).ok()
    } else if crate::artemis::split_artemis_path(name).is_some() {
        crate::artemis::read_archive_entry_bytes(root, name).ok()
    } else {
        let path = Path::new(name);
        let safe = !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            None
        } else {
            let direct = root.join(path);
            if direct.is_file() {
                std::fs::read(&direct).ok()
            } else {
                std::fs::read(root.join("fonts").join(path)).ok()
            }
        }
    };
    let raw = raw?;
    let data = crate::wrap::decode_font(raw)?;
    if FontFace::new(&data, 0, None).is_none() {
        return None;
    }
    Some(LoadedFont {
        data,
        face_index: 0,
        weight: None,
    })
}

fn resolve_system_family(name: &str) -> Option<LoadedFont> {
    let query = format!("{name}:lang=ja");
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\t%{index}\n", &query])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next()?;
    let mut parts = line.split('\t');
    let file = parts.next()?.trim();
    let index: u32 = parts.next().unwrap_or("0").trim().parse().unwrap_or(0);
    let font = load_font_file(Path::new(file), Some(index & 0xffff), Some(700.0))?;
    font_supports_cjk(&font).then_some(font)
}

fn load_font_bytes(root: &Path, wanted: Option<&str>) -> Result<LoadedFont> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(name) = wanted {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    candidates.extend(list_game_fonts(root));
    candidates.extend(list_system_cjk_families());
    for name in ["Noto Sans CJK JP", "Noto Serif CJK JP", "Noto Sans CJK SC"] {
        candidates.push(name.to_string());
    }
    let mut seen: HashSet<String> = HashSet::new();
    for name in candidates {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(font) = load_named_game_font(root, &name) {
            return Ok(font);
        }
        if let Some(font) = resolve_system_family(&name) {
            return Ok(font);
        }
    }
    Err(anyhow!(
        "no usable font found in {} or installed system fonts",
        root.join("fonts").display()
    ))
}

fn has_transparent_background(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> bool {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let ring = 4i32;
    let rx0 = (x0 as i32 - ring).max(0) as u32;
    let ry0 = (y0 as i32 - ring).max(0) as u32;
    let rx1 = (x1 as i32 + ring).min(w as i32) as u32;
    let ry1 = (y1 as i32 + ring).min(h as i32) as u32;
    let mut total = 0u64;
    let mut clear = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
            if inside {
                continue;
            }
            total += 1;
            if img.get_pixel(x, y).0[3] < 32 {
                clear += 1;
            }
        }
    }
    total > 0 && clear as f64 / total as f64 > 0.6
}

fn max_alpha_in_rect(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> u8 {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let mut max_a = 0u8;
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            max_a = max_a.max(img.get_pixel(x, y).0[3]);
        }
    }
    max_a
}

fn median_ring_alpha(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> u8 {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 4).max(0) as u32;
    let ry0 = (y0 as i32 - 4).max(0) as u32;
    let rx1 = (x1 as i32 + 4).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 4).min(h as i32) as u32;
    let mut alphas = Vec::new();
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let a = img.get_pixel(x, y).0[3];
            if a >= 4 {
                alphas.push(a);
            }
        }
    }
    if alphas.is_empty() {
        return 255;
    }
    alphas.sort_unstable();
    alphas[alphas.len() / 2]
}

fn parse_hex_color(spec: &str) -> Option<[u8; 4]> {
    let raw = spec.trim();
    let raw = raw.strip_prefix('#').unwrap_or(raw);
    if raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
        let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
        let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
        Some([r, g, b, 255])
    } else {
        None
    }
}

fn color_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

/// True when `p` lies close to the line segment between `a` and `b` (used to
/// recognize anti-aliased blend clusters between two pure text colors or
/// between a text color and the background).
fn near_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> bool {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let denom = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if denom < 1.0 {
        return false;
    }
    let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / denom;
    if !(0.08..=0.92).contains(&t) {
        return false;
    }
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    color_dist(p, proj) < 28.0
}

