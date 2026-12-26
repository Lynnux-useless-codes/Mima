#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_refine(img: &image::RgbaImage, mut region: ImageTextRegion) -> ImageTextRegion {
        if let Some((x0, y0, x1, y1)) = refine_region_box(img, &region) {
            region.x0 = x0;
            region.y0 = y0;
            region.x1 = x1;
            region.y1 = y1;
        }
        region
    }

    #[test]
    fn parses_fenced_answer_and_sorts_by_position() {
        let answer = "```json\n{\"items\":[\
            {\"text\":\"1000\",\"bbox\":[247,688,283,705]},\
            {\"text\":\"SR\",\"bbox\":[234,456,278,490]},\
            {\"text\":\"サンダー\",\"bbox\":[231,595,281,616]}\
        ]}\n```";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        let texts: Vec<&str> = regions.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["SR", "サンダー", "1000"]);
        assert_eq!(regions[1].pixel_rect(1157, 874), (267, 520, 325, 538));
    }

    #[test]
    fn parses_empty_and_scales_pixel_coordinates() {
        assert!(parse_ocr_answer("{\"items\":[]}", 100, 100)
            .unwrap()
            .is_empty());

        let answer = "{\"items\":[{\"text\":\"label\",\"bbox\":[1100,500,1150,550]}]}";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        assert_eq!(regions.len(), 1);
        assert!((regions[0].x0 - 950.73).abs() < 0.5);
        assert!((regions[0].y0 - 572.08).abs() < 0.5);
    }

    #[test]
    fn parses_optional_ai_color_hints() {
        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"fill\":\"#AbC\",\"outline\":\"#112233\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#aabbcc"));
        assert_eq!(regions[0].ai_outline_color.as_deref(), Some("#112233"));
        assert!(regions[0].fill_color.is_none());
        assert!(regions[0].outline_color.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"inner\":\"#fff\",\"outer\":\"\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#ffffff"));
        assert!(regions[0].ai_outline_color.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"rotation\":\"-12.5°\"}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_rotation, Some(-12.5));
        assert!(regions[0].rotation.is_none());

        let answer = "{\"items\":[{\"text\":\"Go\",\"bbox\":[0,0,500,200],\"angle\":200}]}";
        let regions = parse_ocr_answer(answer, 100, 100).unwrap();
        assert_eq!(regions[0].ai_rotation, Some(180.0));
    }

    #[test]
    fn drops_tiny_region_contained_in_larger_line() {
        let mk = |text: &str, x0: f32, y0: f32, x1: f32, y1: f32| ImageTextRegion {
            text: text.into(),
            x0,
            y0,
            x1,
            y1,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        };
        let mut regions = vec![
            mk("オークの", 395.0, 218.0, 604.0, 337.0),
            mk("Ore no", 504.0, 297.0, 538.0, 310.0),
            mk("ダンジョン経営", 279.0, 334.0, 735.0, 460.0),
        ];
        drop_contained_duplicates(&mut regions);
        let texts: Vec<&str> = regions.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["オークの", "ダンジョン経営"]);
    }

    #[test]
    fn parses_missing_closing_brace_and_nested_bbox() {
        let answer = "```json\n{\n  \"items\": [\n    {\n      \"text\": \"サンダー\",\n      \"bbox\": [\n        [218,596,274,613]\n      ],\n      \"fill\": \"#ffffff\",\n      \"outline\": \"#000000\"\n    }\n  ]\n```";
        let regions = parse_ocr_answer(answer, 1157, 874).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "サンダー");
        assert_eq!(regions[0].pixel_rect(1157, 874), (252, 521, 317, 536));
        assert_eq!(regions[0].ai_fill_color.as_deref(), Some("#ffffff"));
        assert_eq!(regions[0].ai_outline_color.as_deref(), Some("#000000"));
    }

    #[test]
    fn skips_invalid_items() {
        let answer = "{\"items\":[{\"text\":\"\",\"bbox\":[0,0,10,10]},{\"text\":\"ok\",\"bbox\":[0,0]},{\"text\":\"good\",\"bbox\":[10,20,30,40]}]}";
        let regions = parse_ocr_answer(answer, 0, 0).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "good");
    }

    #[test]
    fn refines_boxes_to_light_text_pixels() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([80, 40, 40, 255]));
        for y in 40..56 {
            for x in 80..131 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let mut regions = vec![ImageTextRegion {
            text: "hello".into(),
            x0: 300.0,
            y0: 300.0,
            x1: 800.0,
            y1: 700.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        }];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined.pixel_rect(200, 100), (80, 40, 131, 56));
    }

    #[test]
    fn refines_boxes_on_transparent_text_layers() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([0, 0, 0, 0]));
        for y in 20..36 {
            for x in 50..101 {
                img.put_pixel(x, y, image::Rgba([60, 60, 60, 255]));
            }
        }
        let mut regions = vec![ImageTextRegion {
            text: "ダイアログ".into(),
            x0: 200.0,
            y0: 100.0,
            x1: 600.0,
            y1: 500.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        }];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined.pixel_rect(200, 100), (50, 20, 101, 36));
    }

    #[test]
    fn keeps_original_box_when_no_text_pixels_match() {
        let img = image::RgbaImage::from_pixel(200, 100, image::Rgba([120, 80, 60, 255]));
        let original = ImageTextRegion {
            text: "x".into(),
            x0: 100.0,
            y0: 100.0,
            x1: 200.0,
            y1: 200.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        };
        let mut regions = vec![original.clone()];
        let refined = pixel_refine(&img, regions.remove(0));
        assert_eq!(refined, original);
    }

    #[test]
    fn detects_whole_text_line_even_when_region_is_partial() {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([20, 20, 20, 255]));
        for y in 30..45 {
            for x in (60..70).chain(75..95).chain(100..141) {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let lines = detect_text_lines(&img, false);
        assert!(lines.contains(&(60, 30, 140, 44)), "lines={lines:?}");
        // Model box only covers the first glyph and starts too far left.
        let region = ImageTextRegion {
            text: "hello".into(),
            x0: 280.0,
            y0: 280.0,
            x1: 370.0,
            y1: 500.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        };
        let matched = match_line_box(200, 100, &region, &lines).unwrap();
        assert_eq!(matched, (60, 30, 140, 44));
    }

    #[test]
    fn masks_hidden_regions_and_filters_results() {
        let mut img = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 100, 50, 255]));
        let mask = ImageMaskRegion {
            x0: 200.0,
            y0: 200.0,
            x1: 400.0,
            y1: 400.0,
            name: String::new(),
        };
        apply_exclude_masks(&mut img, std::slice::from_ref(&mask));
        assert_eq!(img.get_pixel(25, 25).0, [96, 96, 96, 255]);
        assert_eq!(img.get_pixel(10, 10).0, [200, 100, 50, 255]);
        let inside = ImageTextRegion {
            text: "x".into(),
            x0: 220.0,
            y0: 220.0,
            x1: 320.0,
            y1: 320.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        };
        let outside = ImageTextRegion {
            text: "y".into(),
            x0: 500.0,
            y0: 500.0,
            x1: 600.0,
            y1: 600.0,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
                    wrap: false,
                    font_size: None,
            alignment: None,
        };
        assert!(region_covered_by_mask(&inside, &mask));
        assert!(!region_covered_by_mask(&outside, &mask));
    }

    #[test]
    fn detects_badge_like_text() {
        assert!(is_badge_like_text("N"));
        assert!(is_badge_like_text("SR"));
        assert!(is_badge_like_text("SSR+"));
        assert!(!is_badge_like_text("1000"));
        assert!(!is_badge_like_text("ツリーガード"));
        assert_eq!(normalize_ocr_text(" S R "), "sr");
    }

    #[test]
    fn image_text_region_wrap_and_font_size_roundtrip() {
        let base: ImageTextRegion = serde_json::from_str(
            r#"{"text":"Mina's Secret Base","x0":0,"y0":0,"x1":100,"y1":100}"#,
        )
        .unwrap();
        assert!(!base.wrap);
        assert!(base.font_size.is_none());
        let plain = serde_json::to_string(&base).unwrap();
        assert!(!plain.contains("\"wrap\""));
        assert!(!plain.contains("font_size"));
        let mut styled = base.clone();
        styled.wrap = true;
        styled.font_size = Some(12.5);
        let encoded = serde_json::to_string(&styled).unwrap();
        assert!(encoded.contains("\"wrap\":true"));
        assert!(encoded.contains("\"font_size\":12.5"));
        let decoded: ImageTextRegion = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.wrap);
        assert_eq!(decoded.font_size, Some(12.5));
    }
}
