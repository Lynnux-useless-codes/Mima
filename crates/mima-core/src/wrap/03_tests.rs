#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: f32) -> MessageLayout {
        MessageLayout {
            enabled: true,
            font_px: 20.0,
            usable: width,
            usable_face: width,
            widths: None,
        }
    }

    fn assert_fits(layout: &MessageLayout, text: &str, max: f32) {
        for line in text.split('\n') {
            let width: f32 = layout.atomize(line).iter().map(|atom| atom.width).sum();
            assert!(width <= max + 0.01, "{line:?} is {width}px > {max}px");
        }
    }

    #[test]
    fn wraps_words_without_splitting_them() {
        let layout = layout(120.0);
        let text = layout.wrap_dialogue(
            "You can adjust the BGM and sound effect volumes in the options.",
            false,
        );
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 120.0);
        for word in ["adjust", "options", "volumes"] {
            assert!(text.contains(word), "word {word} was split: {text:?}");
        }
    }

    #[test]
    fn keeps_control_codes_and_icon_width() {
        let layout = layout(160.0);
        let text = layout.wrap_dialogue(
            "\\C[2]Hello there\\C[0] \\I[5]this is a longer line that must wrap",
            false,
        );
        assert!(text.starts_with("\\C[2]Hello"));
        assert!(text.contains("\\I[5]"));
        assert_eq!(text.matches("\\C[2]").count(), 1);
        assert_eq!(text.matches("\\C[0]").count(), 1);
        assert_fits(&layout, &text, 160.0);
    }

    #[test]
    fn preserves_paragraphs_and_indentation() {
        let layout = layout(130.0);
        let text = layout.wrap_dialogue("  first paragraph here\n\nsecond", false);
        let lines: Vec<&str> = text.split('\n').collect();
        assert!(lines[0].starts_with("  first"));
        assert!(lines.iter().any(|line| line.is_empty()));
        assert!(lines.last().unwrap().starts_with("second"));
        assert!(text.contains("  paragraph"));
    }

    #[test]
    fn breaks_cjk_between_characters() {
        let layout = layout(50.0);
        let text = layout.wrap_dialogue("これはとても長い日本語の文章です", false);
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 50.0);
    }

    #[test]
    fn hard_breaks_a_word_longer_than_the_line() {
        let layout = layout(40.0);
        let text = layout.wrap_dialogue("Supercalifragilisticexpialidocious", false);
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 40.0);
    }

    #[test]
    fn skit_message_window_uses_bubble_image_width() {
        let root = std::env::temp_dir().join(format!(
            "mima-wrap-skit-{}",
            std::process::id()
        ));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("System.json"),
            serde_json::json!({
                "advanced": {"uiAreaWidth": 1440, "fontSize": 30, "mainFontFilename": "nishiki-teki_mod.ttf"}
            })
            .to_string(),
        )
        .unwrap();
        let plugins = serde_json::json!([{
            "name": "inazuma/SkitMessageWindow",
            "status": true,
            "description": "",
            "parameters": {
                "textOffsetX": "65",
                "textRightMargin": "55",
                "defaultWindow": "{\"x\":\"0\",\"y\":\"-50\",\"width\":\"725\"}"
            }
        }]);
        let plugins_text = format!("var $plugins = {};\n", plugins);
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("js").join("plugins.js"), plugins_text).unwrap();
        let img_dir = root.join("img").join("ui").join("message");
        std::fs::create_dir_all(&img_dir).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&776u32.to_be_bytes());
        png.extend_from_slice(&264u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&[0, 0, 0, 0]);
        std::fs::write(img_dir.join("right.png"), &png).unwrap();

        let layout = MessageLayout::load(&data, &HashSet::new(), true);
        assert_eq!(layout.usable, 628.0);
        assert_eq!(layout.usable_face, 628.0);
        let text = layout.wrap_dialogue(
            "When it reaches its limit, either handle it yourself or ask someone to help release it!",
            false,
        );
        assert!(text.lines().count() >= 2, "expected wrapping, got {text:?}");
        assert_fits(&layout, &text, 628.0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_escape_codes() {
        assert_eq!(
            parse_escape("\\C[12]x", 0).map(|(t, c, p, e)| (t, c, p, e)),
            Some(("\\C[12]", "C".into(), Some(12), 6))
        );
        assert_eq!(
            parse_escape("\\FS[22]x", 0).map(|(t, c, p, e)| (t, c, p, e)),
            Some(("\\FS[22]", "FS".into(), Some(22), 7))
        );
        assert_eq!(
            parse_escape("\\acHello", 0).map(|(t, c, _, e)| (t, c, e)),
            Some(("\\ac", "AC".into(), 3))
        );
        assert!(parse_escape("plain", 0).is_none());
    }

    #[test]
    fn woff_decoder_rebuilds_sfnt_header() {
        // Minimal WOFF with one uncompressed table.
        let mut woff = Vec::new();
        woff.extend_from_slice(b"wOFF");
        woff.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // flavor
        woff.extend_from_slice(&0u32.to_be_bytes()); // length (unused)
        woff.extend_from_slice(&1u16.to_be_bytes()); // numTables
        woff.extend_from_slice(&0u16.to_be_bytes()); // reserved
        woff.extend_from_slice(&0u32.to_be_bytes()); // totalSfntSize
        woff.extend_from_slice(&0u16.to_be_bytes()); // major
        woff.extend_from_slice(&0u16.to_be_bytes()); // minor
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaOffset
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaOrigLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // privOffset
        woff.extend_from_slice(&0u32.to_be_bytes()); // privLength
        let table = [1u8, 2, 3, 4];
        woff.extend_from_slice(b"head");
        woff.extend_from_slice(&64u32.to_be_bytes()); // offset
        woff.extend_from_slice(&4u32.to_be_bytes()); // compLength
        woff.extend_from_slice(&4u32.to_be_bytes()); // origLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // checksum
        woff.extend_from_slice(&table);

        let sfnt = decompress_woff(&woff).expect("woff decodes");
        assert_eq!(&sfnt[0..4], &0x0001_0000u32.to_be_bytes());
        assert_eq!(&sfnt[12..16], b"head");
        assert_eq!(&sfnt[20..24], &28u32.to_be_bytes());
        assert_eq!(&sfnt[24..28], &4u32.to_be_bytes());
        assert_eq!(&sfnt[28..32], &table);
    }
}
