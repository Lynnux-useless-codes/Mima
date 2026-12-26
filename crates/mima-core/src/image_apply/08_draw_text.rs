fn draw_text(out: &mut image::RgbaImage, item: &Prepared, font: &LoadedFont) -> bool {
    let translation = item
        .region
        .translation
        .as_deref()
        .unwrap_or("")
        .trim();
    if translation.is_empty() {
        return false;
    }
    let Some(face) = FontFace::new(&font.data, font.face_index, font.weight) else {
        return false;
    };
    let units = face.units_per_em() as f32;
    if units <= 0.0 {
        return false;
    }
    let (x0, y0, x1, y1) = item.rect;
    let box_w = (x1.saturating_sub(x0)).max(1) as f32;
    let box_h = (y1.saturating_sub(y0)).max(1) as f32;
    let line = translation.replace('\n', " ");
    let asc = face.ascender();
    let desc = face.descender();
    let rotation = effective_rotation(item.region);
    let align = item
        .region
        .alignment
        .unwrap_or(ImageTextAlign::Center);
    if item.region.wrap {
        return draw_wrapped_text(
            out, item, &face, translation, rotation, box_w, box_h, units, asc, desc,
        );
    }

    if rotation.abs() < 0.01 {
        let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
        let mut scale = font_px / units;
        let width = measure_text(&face, &line, scale);
        let avail_w = box_w + 4.0;
        if width > avail_w && width > 0.0 {
            font_px = (font_px * avail_w / width).max(4.0);
            scale = font_px / units;
        }

        let pad = 4i32;
        let pw = (box_w as u32 + (pad * 2) as u32).max(1);
        let ph = (box_h as u32 + (pad * 2) as u32).max(1);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
            return false;
        };
        let center_x = pad as f32 + box_w / 2.0;
        let center_y = pad as f32 + box_h / 2.0;
        let Some(path) = build_aligned_text_path(
            &face, &line, scale, asc, desc, center_x, center_y, box_w, align,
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

    // Tilted text: rotate around the box center and fit the rotated ink
    // bounds inside the original box (plus a little padding for antialiasing).
    let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
    let mut scale = font_px / units;
    let avail_w = box_w + 4.0;
    let avail_h = box_h + 4.0;
    let rotate_transform = tiny_skia::Transform::from_rotate(rotation);
    let build_rotated = |scale: f32| -> Option<tiny_skia::Path> {
        build_aligned_text_path(
            &face, &line, scale, asc, desc, 0.0, 0.0, box_w, align,
        )?
        .transform(rotate_transform)
    };
    let Some(mut path) = build_rotated(scale) else {
        return false;
    };
    let bounds = path.bounds();
    let mut fit = 1.0f32;
    if bounds.width() > avail_w && bounds.width() > 0.0 {
        fit = fit.min(avail_w / bounds.width());
    }
    if bounds.height() > avail_h && bounds.height() > 0.0 {
        fit = fit.min(avail_h / bounds.height());
    }
    if fit < 1.0 {
        font_px = (font_px * fit).max(4.0);
        scale = font_px / units;
        let Some(scaled) = build_rotated(scale) else {
            return false;
        };
        path = scaled;
    }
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

/// Source-over RGB blending that keeps the destination pixel's alpha. Used
/// when lettering shares a semi-transparent layer's opacity (e.g. a faded UI
/// panel): text changes color without making the panel more opaque.
fn blend_pixel_preserve_alpha(dst: &mut image::Rgba<u8>, src: tiny_skia::ColorU8) {
    let sa = src.alpha() as f32 / 255.0;
    if sa <= 0.0 {
        return;
    }
    if dst.0[3] == 0 {
        blend_pixel(dst, src);
        return;
    }
    let sr = src.red() as f32;
    let sg = src.green() as f32;
    let sb = src.blue() as f32;
    let r = sr * sa + dst.0[0] as f32 * (1.0 - sa);
    let g = sg * sa + dst.0[1] as f32 * (1.0 - sa);
    let b = sb * sa + dst.0[2] as f32 * (1.0 - sa);
    *dst = image::Rgba([
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        dst.0[3],
    ]);
}

fn blend_pixel(dst: &mut image::Rgba<u8>, src: tiny_skia::ColorU8) {
    let sa = src.alpha() as f32 / 255.0;
    let da = dst.0[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        *dst = image::Rgba([0, 0, 0, 0]);
        return;
    }
    let sr = src.red() as f32;
    let sg = src.green() as f32;
    let sb = src.blue() as f32;
    let r = (sr * sa + dst.0[0] as f32 * da * (1.0 - sa)) / out_a;
    let g = (sg * sa + dst.0[1] as f32 * da * (1.0 - sa)) / out_a;
    let b = (sb * sa + dst.0[2] as f32 * da * (1.0 - sa)) / out_a;
    *dst = image::Rgba([
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]);
}

