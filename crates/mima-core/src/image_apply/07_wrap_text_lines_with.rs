fn wrap_text_lines_with<F>(text: &str, max_width: f32, measure: &F) -> Vec<String>
where
    F: Fn(&str) -> f32,
{
    let max_width = max_width.max(1.0);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if measure(&candidate) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if measure(word) <= max_width {
                current = word.to_string();
            } else {
                for ch in word.chars() {
                    let mut next = current.clone();
                    next.push(ch);
                    if !current.is_empty() && measure(&next) > max_width {
                        lines.push(std::mem::take(&mut current));
                    }
                    current.push(ch);
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn wrap_lines_for_face(
    face: &FontFace,
    text: &str,
    scale: f32,
    max_width: f32,
) -> Vec<String> {
    wrap_text_lines_with(text, max_width, &|line| measure_text(face, line, scale))
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0xac00..=0xd7af
    )
}

/// How much the font must shrink so every space-separated non-CJK word fits
/// on one line. CJK text is allowed to break between characters.
fn latin_word_fit_factor(
    face: &FontFace,
    text: &str,
    scale: f32,
    max_width: f32,
) -> f32 {
    let mut fit = 1.0_f32;
    for paragraph in text.split('\n') {
        for word in paragraph.split_whitespace() {
            if word.chars().any(is_cjk_char) {
                continue;
            }
            let width = measure_text(face, word, scale);
            if width > max_width && width > 0.0 {
                fit = fit.min(max_width / width);
            }
        }
    }
    fit.clamp(0.01, 1.0)
}

fn manual_font_px(item: &Prepared, auto_px: f32) -> f32 {
    item.region
        .font_size
        .filter(|v| v.is_finite() && *v >= 4.0)
        .unwrap_or(auto_px)
}

fn fit_wrapped_font_px(
    face: &FontFace,
    text: &str,
    units: f32,
    asc: f32,
    desc: f32,
    avail_w: f32,
    avail_h: f32,
    upper: f32,
) -> f32 {
    let min_px = 4.0_f32;
    let upper = upper.max(min_px);
    let try_fit = |require_whole_words: bool| -> Option<f32> {
        let mut lo = min_px;
        let mut hi = upper;
        let mut best: Option<f32> = None;
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            let scale = mid / units;
            let (_, widest, total_h) =
                wrapped_layout_metrics(face, text, scale, avail_w, asc, desc);
            let whole_words_ok = !require_whole_words
                || latin_word_fit_factor(face, text, scale, avail_w) >= 0.999;
            if widest <= avail_w + 0.01
                && total_h <= avail_h + 0.01
                && whole_words_ok
            {
                best = Some(mid);
                lo = mid;
            } else {
                hi = mid;
            }
        }
        best
    };
    try_fit(true).or_else(|| try_fit(false)).unwrap_or(min_px)
}

fn wrapped_layout_metrics(
    face: &FontFace,
    text: &str,
    scale: f32,
    max_width: f32,
    asc: f32,
    desc: f32,
) -> (Vec<String>, f32, f32) {
    let lines = wrap_lines_for_face(face, text, scale, max_width);
    let widest = lines
        .iter()
        .map(|line| measure_text(face, line, scale))
        .fold(0.0_f32, f32::max);
    let line_height = (asc - desc).max(1.0) * scale;
    let line_step = line_height * 1.06;
    let total_h = if lines.is_empty() {
        0.0
    } else {
        line_height + (lines.len().saturating_sub(1) as f32) * line_step
    };
    (lines, widest, total_h)
}

fn build_aligned_lines_path(
    face: &FontFace,
    lines: &[String],
    scale: f32,
    asc: f32,
    desc: f32,
    center_x: f32,
    center_y: f32,
    line_step: f32,
    box_w: f32,
    align: ImageTextAlign,
) -> Option<tiny_skia::Path> {
    let line_height = (asc - desc).max(1.0) * scale;
    let total_h =
        line_height + (lines.len().saturating_sub(1) as f32) * line_step;
    let top = center_y - total_h * 0.5;
    let first_baseline = top + asc * scale;
    let mut path_builder = tiny_skia::PathBuilder::new();
    let mut has_ink = false;
    for (line_index, line) in lines.iter().enumerate() {
        let baseline_y = first_baseline + line_index as f32 * line_step;
        let width = measure_text(face, line, scale);
        let mut pen_x = match align {
            ImageTextAlign::Left => center_x - box_w / 2.0,
            ImageTextAlign::Right => center_x + box_w / 2.0 - width,
            ImageTextAlign::Center => center_x - width / 2.0,
        };
        for ch in line.chars() {
            let glyph = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index('?'));
            let Some(glyph) = glyph else {
                continue;
            };
            let advance = face.glyph_hor_advance(glyph).unwrap_or(0.0) * scale;
            if ch != ' ' {
                let mut builder = GlyphBuilder {
                    builder: &mut path_builder,
                    origin_x: pen_x,
                    baseline_y,
                    scale,
                };
                face.outline_glyph(glyph, &mut builder);
                has_ink = true;
            }
            pen_x += advance;
        }
    }
    if has_ink {
        path_builder.finish()
    } else {
        None
    }
}

fn draw_wrapped_text(
    out: &mut image::RgbaImage,
    item: &Prepared,
    face: &FontFace,
    translation: &str,
    rotation: f32,
    box_w: f32,
    box_h: f32,
    units: f32,
    asc: f32,
    desc: f32,
) -> bool {
    let (x0, y0, _, _) = item.rect;
    let avail_w = box_w + 4.0;
    let avail_h = box_h + 4.0;
    let align = item
        .region
        .alignment
        .unwrap_or(ImageTextAlign::Center);

    if rotation.abs() < 0.01 {
        let upper = manual_font_px(item, (box_h * 1.25).max(6.0));
        let font_px = fit_wrapped_font_px(
            face, translation, units, asc, desc, avail_w, avail_h, upper,
        );
        let scale = font_px / units;
        let lines = wrap_lines_for_face(face, translation, scale, avail_w);
        let line_step = (asc - desc).max(1.0) * scale * 1.06;
        let pad = 4i32;
        let pw = (box_w as u32 + (pad * 2) as u32).max(1);
        let ph = (box_h as u32 + (pad * 2) as u32).max(1);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
            return false;
        };
        let center_x = pad as f32 + box_w / 2.0;
        let center_y = pad as f32 + box_h / 2.0;
        let Some(path) = build_aligned_lines_path(
            face, &lines, scale, asc, desc, center_x, center_y, line_step, box_w, align,
        ) else {
            return false;
        };
        paint_text_path(
            &mut pixmap,
            &path,
            &item.style,
            font_px,
            tiny_skia::Transform::identity(),
            item.text_opacity,
        );
        composite_pixmap(
            out,
            &pixmap,
            x0 as i64 - pad as i64,
            y0 as i64 - pad as i64,
            pw,
            ph,
            item.preserve_bg_alpha,
        );
        return true;
    }

    let rotate_transform = tiny_skia::Transform::from_rotate(rotation);
    let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
    let mut chosen: Option<tiny_skia::Path> = None;
    let mut chosen_font_px = font_px;
    for _ in 0..12 {
        let scale = font_px / units;
        let lines = wrap_lines_for_face(face, translation, scale, avail_w);
        let line_step = (asc - desc).max(1.0) * scale * 1.06;
        let Some(base_path) = build_aligned_lines_path(
            face, &lines, scale, asc, desc, 0.0, 0.0, line_step, box_w, align,
        ) else {
            break;
        };
        let Some(rotated) = base_path.transform(rotate_transform) else {
            break;
        };
        let bounds = rotated.bounds();
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            break;
        }
        let fit_w = if bounds.width() > avail_w {
            avail_w / bounds.width()
        } else {
            1.0
        };
        let fit_h = if bounds.height() > avail_h {
            avail_h / bounds.height()
        } else {
            1.0
        };
        let word_fit = latin_word_fit_factor(face, translation, scale, avail_w);
        let fit = fit_w.min(fit_h).min(word_fit).min(1.0);
        chosen = Some(rotated);
        chosen_font_px = font_px;
        if fit >= 0.995 {
            break;
        }
        let next = (font_px * fit).max(4.0);
        if (font_px - next).abs() < 0.05 {
            break;
        }
        font_px = next;
    }
    let Some(path) = chosen else {
        return false;
    };
    font_px = chosen_font_px;
    let bounds = path.bounds();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return false;
    }
    let outline_w = if item.style.outline.is_some() {
        (font_px * 0.10).clamp(1.2, 4.0)
    } else {
        0.0
    };
    let margin = outline_w * 0.5 + 2.0;
    let center_img_x = x0 as f32 + box_w / 2.0;
    let center_img_y = y0 as f32 + box_h / 2.0;
    let min_x = bounds.left() - margin;
    let min_y = bounds.top() - margin;
    let max_x = bounds.right() + margin;
    let max_y = bounds.bottom() + margin;
    let dest_x = (center_img_x + min_x).floor() as i64;
    let dest_y = (center_img_y + min_y).floor() as i64;
    let pw = ((center_img_x + max_x).ceil() as i64 - dest_x).max(1) as u32;
    let ph = ((center_img_y + max_y).ceil() as i64 - dest_y).max(1) as u32;
    let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
        return false;
    };
    let transform = tiny_skia::Transform::from_translate(
        center_img_x - dest_x as f32,
        center_img_y - dest_y as f32,
    );
    paint_text_path(
        &mut pixmap,
        &path,
        &item.style,
        font_px,
        transform,
        item.text_opacity,
    );
    composite_pixmap(
        out,
        &pixmap,
        dest_x,
        dest_y,
        pw,
        ph,
        item.preserve_bg_alpha,
    );
    true
}

