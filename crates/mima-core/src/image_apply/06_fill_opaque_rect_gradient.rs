fn fill_opaque_rect_gradient(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    rect: (u32, u32, u32, u32),
) {
    let (w, h) = out.dimensions();
    let (x0, y0, x1, y1) = rect;
    let fallback = average_ring_rgba(base, rect);
    for y in y0..y1.min(h) {
        let left = if x0 > 0 {
            sample_column_rgba(base, x0 - 1, y)
        } else {
            None
        };
        let right = if x1 < w {
            sample_column_rgba(base, x1, y)
        } else {
            None
        };
        let (c0, c1) = match (left, right) {
            (Some(l), Some(r)) => (l, r),
            (Some(l), None) => (l, l),
            (None, Some(r)) => (r, r),
            (None, None) => (fallback, fallback),
        };
        let span = (x1.saturating_sub(x0)).max(1) as f32;
        for x in x0..x1.min(w) {
            let t = if x1 > x0 {
                (x - x0) as f32 / span
            } else {
                0.0
            };
            let mix = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * t).round() as u8
            };
            out.put_pixel(
                x,
                y,
                image::Rgba([
                    mix(c0[0], c1[0]),
                    mix(c0[1], c1[1]),
                    mix(c0[2], c1[2]),
                    mix(c0[3], c1[3]),
                ]),
            );
        }
    }
}

fn erase_box(out: &mut image::RgbaImage, item: &Prepared, base: &image::RgbaImage) {
    if item.transparent_bg {
        let (w, h) = out.dimensions();
        let (x0, y0, x1, y1) = item.padded;
        let bg = transparent_ring_rgb(base, item.padded);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                out.put_pixel(x, y, image::Rgba([bg[0], bg[1], bg[2], 0]));
            }
        }
    } else {
        fill_opaque_rect_gradient(out, base, item.padded);
    }
}

fn sample_column_rgba(img: &image::RgbaImage, x: u32, y: u32) -> Option<[u8; 4]> {
    let (w, h) = img.dimensions();
    if x >= w || y >= h {
        return None;
    }
    let mut sum = [0u64; 4];
    let mut n = 0u64;
    let y0 = y.saturating_sub(1);
    let y1 = (y + 1).min(h.saturating_sub(1));
    for yy in y0..=y1 {
        let [r, g, b, a] = img.get_pixel(x, yy).0;
        if a < 4 {
            continue;
        }
        sum[0] += r as u64;
        sum[1] += g as u64;
        sum[2] += b as u64;
        sum[3] += a as u64;
        n += 1;
    }
    (n > 0).then(|| {
        [
            (sum[0] / n) as u8,
            (sum[1] / n) as u8,
            (sum[2] / n) as u8,
            (sum[3] / n) as u8,
        ]
    })
}

fn average_ring_rgba(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 4] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 3).max(0) as u32;
    let ry0 = (y0 as i32 - 3).max(0) as u32;
    let rx1 = (x1 as i32 + 3).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 3).min(h as i32) as u32;
    let mut sum = [0u64; 4];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a < 4 {
                continue;
            }
            sum[0] += r as u64;
            sum[1] += g as u64;
            sum[2] += b as u64;
            sum[3] += a as u64;
            n += 1;
        }
    }
    if n == 0 {
        [96, 96, 96, 255]
    } else {
        [
            (sum[0] / n) as u8,
            (sum[1] / n) as u8,
            (sum[2] / n) as u8,
            (sum[3] / n) as u8,
        ]
    }
}

fn average_ring(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 3).max(0) as u32;
    let ry0 = (y0 as i32 - 3).max(0) as u32;
    let rx1 = (x1 as i32 + 3).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 3).min(h as i32) as u32;
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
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
    if n == 0 {
        [96, 96, 96]
    } else {
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }
}

fn restore_hidden(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    exclude: &[crate::images::ImageMaskRegion],
) {
    let (w, h) = out.dimensions();
    for mask in exclude {
        let (x0, y0, x1, y1) = mask.pixel_rect(w, h);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                *out.get_pixel_mut(x, y) = *base.get_pixel(x, y);
            }
        }
    }
}

fn measure_text(face: &FontFace, text: &str, scale: f32) -> f32 {
    let mut width = 0.0;
    for ch in text.chars() {
        let glyph = face
            .glyph_index(ch)
            .or_else(|| face.glyph_index('?'));
        if let Some(glyph) = glyph {
            if let Some(adv) = face.glyph_hor_advance(glyph) {
                width += adv * scale;
            }
        }
    }
    width
}

struct GlyphBuilder<'a> {
    builder: &'a mut tiny_skia::PathBuilder,
    origin_x: f32,
    baseline_y: f32,
    scale: f32,
}

impl GlyphBuilder<'_> {
    fn tx(&self, x: f32) -> f32 {
        self.origin_x + x * self.scale
    }
    fn ty(&self, y: f32) -> f32 {
        self.baseline_y - y * self.scale
    }
}

impl OutlinePen for GlyphBuilder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = self.builder.move_to(self.tx(x), self.ty(y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let _ = self.builder.line_to(self.tx(x), self.ty(y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let _ = self
            .builder
            .quad_to(self.tx(x1), self.ty(y1), self.tx(x), self.ty(y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let _ = self.builder.cubic_to(
            self.tx(x1),
            self.ty(y1),
            self.tx(x2),
            self.ty(y2),
            self.tx(x),
            self.ty(y),
        );
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// Effective rotation in degrees: manual override, then the vision model's
/// hint, else 0. Positive angles tilt clockwise (right side lower).
pub fn effective_rotation(region: &ImageTextRegion) -> f32 {
    let raw = region.rotation.or(region.ai_rotation).unwrap_or(0.0);
    if raw.is_finite() {
        raw.clamp(-180.0, 180.0)
    } else {
        0.0
    }
}

fn build_aligned_text_path(
    face: &FontFace,
    line: &str,
    scale: f32,
    asc: f32,
    desc: f32,
    center_x: f32,
    center_y: f32,
    box_w: f32,
    align: ImageTextAlign,
) -> Option<tiny_skia::Path> {
    let width = measure_text(face, line, scale);
    let baseline_y = center_y + (asc + desc) * scale * 0.5;
    let start_x = match align {
        ImageTextAlign::Left => center_x - box_w / 2.0,
        ImageTextAlign::Right => center_x + box_w / 2.0 - width,
        ImageTextAlign::Center => center_x - width / 2.0,
    };
    let mut pen_x = start_x;
    let mut path_builder = tiny_skia::PathBuilder::new();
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
        }
        pen_x += advance;
    }
    path_builder.finish()
}

fn paint_text_path(
    pixmap: &mut tiny_skia::Pixmap,
    path: &tiny_skia::Path,
    style: &TextStyle,
    font_px: f32,
    transform: tiny_skia::Transform,
    opacity: u8,
) {
    let scale_alpha = |c: [u8; 4]| -> u8 {
        ((c[3] as u32 * opacity as u32 + 127) / 255).min(255) as u8
    };
    if let Some(outline) = style.outline {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(outline[0], outline[1], outline[2], scale_alpha(outline));
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: (font_px * 0.10).clamp(1.2, 4.0),
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pixmap.stroke_path(path, &paint, &stroke, transform, None);
    }
    let fill = style.fill;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(fill[0], fill[1], fill[2], scale_alpha(fill));
    paint.anti_alias = true;
    pixmap.fill_path(
        path,
        &paint,
        tiny_skia::FillRule::Winding,
        transform,
        None,
    );
}

fn composite_pixmap(
    out: &mut image::RgbaImage,
    pixmap: &tiny_skia::Pixmap,
    dest_x: i64,
    dest_y: i64,
    pw: u32,
    ph: u32,
    preserve_dst_alpha: bool,
) {
    let (ow, oh) = out.dimensions();
    let pixels = pixmap.pixels();
    for py in 0..ph {
        for px in 0..pw {
            let src = pixels[(py * pw + px) as usize].demultiply();
            if src.alpha() == 0 {
                continue;
            }
            let dx = dest_x + px as i64;
            let dy = dest_y + py as i64;
            if dx < 0 || dy < 0 || dx >= ow as i64 || dy >= oh as i64 {
                continue;
            }
            let dst = out.get_pixel_mut(dx as u32, dy as u32);
            if preserve_dst_alpha {
                blend_pixel_preserve_alpha(dst, src);
            } else {
                blend_pixel(dst, src);
            }
        }
    }
}

