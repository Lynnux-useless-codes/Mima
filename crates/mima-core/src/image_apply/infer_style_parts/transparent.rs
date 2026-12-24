fn infer_style_transparent(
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
        let mut interior = ([0u64; 3], 0u64);
        let mut boundary = ([0u64; 3], 0u64);
        let alpha_at = |x: i32, y: i32| -> u8 {
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                0
            } else {
                img.get_pixel(x as u32, y as u32).0[3]
            }
        };
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                if a < 128 {
                    continue;
                }
                let xi = x as i32;
                let yi = y as i32;
                let is_boundary = alpha_at(xi - 1, yi) < 128
                    || alpha_at(xi + 1, yi) < 128
                    || alpha_at(xi, yi - 1) < 128
                    || alpha_at(xi, yi + 1) < 128;
                let target = if is_boundary {
                    &mut boundary
                } else {
                    &mut interior
                };
                target.0[0] += r as u64;
                target.0[1] += g as u64;
                target.0[2] += b as u64;
                target.1 += 1;
            }
        }
        if interior.1 >= 4 {
            let f = avg(interior.0, interior.1);
            let o = if boundary.1 >= 4 {
                Some(avg(boundary.0, boundary.1))
            } else {
                None
            };
            let has_outline = o
                .map(|o| {
                    (o[0] as i32 - f[0] as i32).abs()
                        + (o[1] as i32 - f[1] as i32).abs()
                        + (o[2] as i32 - f[2] as i32).abs()
                        > 90
                })
                .unwrap_or(false);
            return TextStyle {
                fill: [f[0], f[1], f[2], 255],
                outline: if has_outline {
                    o.map(|o| [o[0], o[1], o[2], 255])
                } else {
                    None
                },
            };
        }
        if let Some(fill) = ai_fill {
            return TextStyle {
                fill,
                outline: ai_outline,
            };
        }
        let f = if boundary.1 > 0 {
            avg(boundary.0, boundary.1)
        } else {
            [45, 45, 45]
        };
        return TextStyle {
            fill: [f[0], f[1], f[2], 255],
            outline: None,
        };
}
