#[cfg(test)]
mod tests {
    use super::*;

    fn region(fill: Option<&str>, outline: Option<&str>) -> ImageTextRegion {
        ImageTextRegion {
            text: "Test".into(),
            x0: 0.0,
            y0: 0.0,
            x1: 1000.0,
            y1: 1000.0,
            translation: None,
            font: None,
            fill_color: fill.map(str::to_string),
            outline_color: outline.map(str::to_string),
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
            wrap: false,
            font_size: None,
            alignment: None,
        }
    }

    /// Dark glyph filled with a white outline on a colored background.
    fn outlined_glyph(fill: [u8; 4], outline: [u8; 4], bg: [u8; 4]) -> image::RgbaImage {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba(bg));
        for y in 24..56 {
            for x in 28..92 {
                img.put_pixel(x, y, image::Rgba(outline));
            }
        }
        for y in 30..50 {
            for x in 36..84 {
                img.put_pixel(x, y, image::Rgba(fill));
            }
        }
        img
    }

    #[test]
    fn infers_dark_fill_with_light_outline() {
        let img = outlined_glyph(
            [46, 55, 64, 255],
            [255, 255, 255, 255],
            [146, 186, 159, 255],
        );
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [46, 55, 64, 255]);
        assert_eq!(style.outline, Some([255, 255, 255, 255]));
    }

    #[test]
    fn infers_light_fill_with_dark_outline() {
        let img = outlined_glyph(
            [250, 250, 250, 255],
            [28, 36, 52, 255],
            [96, 140, 120, 255],
        );
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [250, 250, 250, 255]);
        assert_eq!(style.outline, Some([28, 36, 52, 255]));
    }

    #[test]
    fn infers_plain_fill_without_outline() {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba([96, 140, 120, 255]));
        for y in 30..50 {
            for x in 28..92 {
                img.put_pixel(x, y, image::Rgba([250, 220, 40, 255]));
            }
        }
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [250, 220, 40, 255]);
        assert_eq!(style.outline, None);
    }

    #[test]
    fn word_wrap_prefers_word_boundaries_and_splits_long_words() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(
            wrap_text_lines_with("Mina's Secret Base", 60.0, &measure),
            vec!["Mina's", "Secret", "Base"]
        );
        assert_eq!(
            wrap_text_lines_with("Mina's\nSecret Base", 120.0, &measure),
            vec!["Mina's", "Secret Base"]
        );
        assert_eq!(
            wrap_text_lines_with("ミナの秘密基地", 50.0, &measure),
            vec!["ミナの秘密", "基地"]
        );
        assert_eq!(
            wrap_text_lines_with("Supercalifragilistic", 50.0, &measure),
            vec!["Super", "calif", "ragil", "istic"]
        );
    }

    #[test]
    fn effective_rotation_prefers_manual_then_ai_hint() {
        let mut r = region(None, None);
        assert_eq!(effective_rotation(&r), 0.0);
        r.ai_rotation = Some(-14.5);
        assert_eq!(effective_rotation(&r), -14.5);
        r.rotation = Some(30.0);
        assert_eq!(effective_rotation(&r), 30.0);
        r.rotation = Some(240.0);
        assert_eq!(effective_rotation(&r), 180.0);
        r.rotation = Some(-240.0);
        assert_eq!(effective_rotation(&r), -180.0);
    }

    #[test]
    fn gradient_fill_preserves_translucent_background_alpha() {
        let base = image::RgbaImage::from_pixel(100, 60, image::Rgba([40, 80, 120, 128]));
        let mut out = base.clone();
        fill_opaque_rect_gradient(&mut out, &base, (20, 20, 70, 45));
        assert_eq!(out.get_pixel(45, 32).0, [40, 80, 120, 128]);
    }

    #[test]
    fn glyph_erase_preserves_layer_alpha() {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba([40, 80, 120, 128]));
        for y in 30..50 {
            for x in 40..70 {
                img.put_pixel(x, y, image::Rgba([250, 250, 250, 128]));
            }
        }
        let mut region = region(None, None);
        region.ai_fill_color = Some("#fafafa".into());
        region.outline_color = Some("none".into());
        let style = TextStyle {
            fill: [250, 250, 250, 255],
            outline: None,
        };
        let item = Prepared {
            region: &region,
            rect: (40, 30, 70, 50),
            padded: (38, 28, 72, 52),
            transparent_bg: false,
            style,
            text_opacity: 255,
            preserve_bg_alpha: true,
        };
        let base = img.clone();
        let mut out = img;
        erase_opaque_items(&mut out, &base, &[&item]);
        assert_eq!(out.get_pixel(55, 40).0[3], 128);
        assert_eq!(out.get_pixel(42, 32).0[3], 128);
    }

    #[test]
    fn preserve_alpha_blend_keeps_layer_opacity() {
        let mut dst = image::Rgba([10, 20, 30, 128]);
        blend_pixel_preserve_alpha(
            &mut dst,
            tiny_skia::ColorU8::from_rgba(255, 255, 255, 255),
        );
        assert_eq!(dst.0, [255, 255, 255, 128]);

        let mut normal = image::Rgba([10, 20, 30, 128]);
        blend_pixel(
            &mut normal,
            tiny_skia::ColorU8::from_rgba(255, 255, 255, 128),
        );
        assert!(normal.0[3] > 128);
    }

    #[test]
    fn opacity_probes_detect_text_and_background_alpha() {
        let mut img = image::RgbaImage::from_pixel(100, 60, image::Rgba([10, 20, 30, 128]));
        for y in 20..40 {
            for x in 30..70 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        assert_eq!(max_alpha_in_rect(&img, (30, 20, 70, 40)), 255);
        assert_eq!(median_ring_alpha(&img, (28, 18, 72, 42)), 128);
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex_color("#12abEF"), Some([0x12, 0xab, 0xef, 255]));
        assert_eq!(parse_hex_color("ffd166"), Some([0xff, 0xd1, 0x66, 255]));
        assert_eq!(parse_hex_color("none"), None);
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(parse_hex_color("#12345"), None);
    }
}
