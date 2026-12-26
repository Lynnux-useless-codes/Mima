fn jpeg_dimensions(data: &[u8]) -> (Option<u32>, Option<u32>) {
    let mut i = 2usize;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        i += 2;
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if marker == 0xDA || marker == 0x01 {
            break;
        }
        if i + 2 > data.len() {
            break;
        }
        let len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if len < 2 || i + len > data.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
        );
        if is_sof && len >= 7 {
            let height = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
            let width = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            return (Some(width), Some(height));
        }
        i += len;
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mima-images-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn fake_png(width: u32, height: u32) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
        data.extend_from_slice(&13u32.to_be_bytes()); // IHDR length
        data.extend_from_slice(b"IHDR");
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&height.to_be_bytes());
        data.extend_from_slice(&[8, 6, 0, 0, 0]);
        data.extend_from_slice(&[0, 0, 0, 0]); // fake CRC, padding beyond 24 bytes
        data
    }

    #[test]
    fn scans_and_decrypts_image_assets() {
        let root = temp_root("scan");
        let key_hex = "00112233445566778899aabbccddeeff";
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(
            root.join("data/System.json"),
            serde_json::json!({"encryptionKey": key_hex, "hasEncryptedImages": true})
                .to_string(),
        )
        .unwrap();
        std::fs::write(pics.join("notes.txt"), b"not an image").unwrap();

        let plain = fake_png(1157, 874);
        std::fs::write(pics.join("plain.png"), &plain).unwrap();

        let key: [u8; 16] = std::array::from_fn(|i| {
            u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap()
        });
        let mut body = plain.clone();
        for (i, b) in key.iter().enumerate() {
            body[i] ^= *b;
        }
        let mut encrypted = RPGMV_HEADER.to_vec();
        encrypted.extend_from_slice(&body);
        std::fs::write(pics.join("secret.png_"), &encrypted).unwrap();

        let assets = scan_image_assets(&root);
        let paths: Vec<&str> = assets.iter().map(|a| a.rel_path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["img/pictures/plain.png", "img/pictures/secret.png_"]
        );
        assert!(!assets[0].encrypted);
        assert!(assets[1].encrypted);

        let info = load_image_preview(&root, "img/pictures/secret.png_").unwrap();
        assert!(info.encrypted);
        assert_eq!(info.format, "PNG");
        assert_eq!(info.width, Some(1157));
        assert_eq!(info.height, Some(874));
        assert_eq!(std::fs::read(&info.cache_path).unwrap(), plain);

        let plain_info = load_image_preview(&root, "img/pictures/plain.png").unwrap();
        assert!(!plain_info.encrypted);
        assert_eq!(std::fs::read(&plain_info.cache_path).unwrap(), plain);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_decrypted_images_into_game_extract_folder() {
        let root = temp_root("export");
        let key_hex = "00112233445566778899aabbccddeeff";
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(
            root.join("data/System.json"),
            serde_json::json!({"encryptionKey": key_hex, "hasEncryptedImages": true})
                .to_string(),
        )
        .unwrap();
        let plain = fake_png(64, 32);
        std::fs::write(pics.join("plain.png"), &plain).unwrap();
        let key: [u8; 16] = std::array::from_fn(|i| {
            u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap()
        });
        let mut body = plain.clone();
        for (i, b) in key.iter().enumerate() {
            body[i] ^= *b;
        }
        let mut encrypted = RPGMV_HEADER.to_vec();
        encrypted.extend_from_slice(&body);
        std::fs::write(pics.join("secret.png_"), &encrypted).unwrap();

        let export_root = export_root_for_game(&root);
        assert_eq!(export_root, root.join("extract"));
        let exported = export_image(&root, "img/pictures/secret.png_", &export_root).unwrap();
        assert_eq!(exported, export_root.join("img/pictures/secret.png"));
        assert_eq!(std::fs::read(&exported).unwrap(), plain);
        let exported_plain =
            export_image(&root, "img/pictures/plain.png", &export_root).unwrap();
        assert_eq!(
            exported_plain,
            export_root.join("img/pictures/plain.png")
        );
        assert_eq!(std::fs::read(&exported_plain).unwrap(), plain);

        // MV loaded root is www; export still lands next to the exe.
        let mv = temp_root("export-mv");
        std::fs::create_dir_all(mv.join("www/img/pictures")).unwrap();
        std::fs::write(mv.join("Game.exe"), b"MZ").unwrap();
        assert_eq!(
            export_root_for_game(&mv.join("www")),
            mv.join("extract")
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&mv);
    }

    #[test]
    fn tlg_reencode_preserves_original_flavour() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 128, 0, 255]),
        ));
        for kind in [TlgType::Tlg5, TlgType::Tlg6] {
            let writer = TlgWriter::from_image(&img, std::collections::HashMap::new(), kind)
                .unwrap();
            let mut original = Cursor::new(Vec::new());
            writer.write_to(&mut original).unwrap();
            let original = original.into_inner();
            let encoded = encode_tlg_image(&original, &img).unwrap();
            assert_eq!(
                tlg::helper::get_tlg_type(&mut Cursor::new(&encoded)).unwrap(),
                Some(kind)
            );
            let decoded = decode_tlg_image(&encoded).unwrap();
            assert_eq!(decoded.dimensions(), (2, 2));
        }
    }

    #[test]
    fn images_jsonl_roundtrip() {
        let root = temp_root("cache");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("Images.jsonl");
        let mut records = vec![
            ImageRecord {
                key: "img/pictures/b.png_".into(),
                include: vec![ImageMaskRegion {
                    x0: 10.0,
                    y0: 20.0,
                    x1: 30.0,
                    y1: 40.0,
                    name: String::new(),
                }],
                exclude: Vec::new(),
                texts: Vec::new(),
            },
            ImageRecord {
                key: "img/pictures/a.png_".into(),
                include: Vec::new(),
                exclude: vec![ImageMaskRegion {
                    x0: 1.0,
                    y0: 2.0,
                    x1: 3.0,
                    y1: 4.0,
                    name: String::new(),
                }],
                texts: vec![crate::ocr::ImageTextRegion {
                    text: "SR".into(),
                    x0: 100.0,
                    y0: 200.0,
                    x1: 300.0,
                    y1: 400.0,
                    translation: Some("Mini Guard".into()),
                    font: Some("mplus-1m-regular.woff".into()),
                    fill_color: Some("#ffd166".into()),
                    outline_color: Some("none".into()),
                    ai_fill_color: Some("#efefef".into()),
                    ai_outline_color: Some("#222222".into()),
                    rotation: Some(12.5),
                    ai_rotation: Some(-8.0),
                            wrap: false,
                            font_size: None,
            alignment: Some(crate::ocr::ImageTextAlign::Right),
        }],
            },
        ];
        save_images_cache(&path, &mut records).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let header: serde_json::Value =
            serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header["version"], 1);
        assert_eq!(header["kind"], "images");
        assert_eq!(header["count"], 2);

        let loaded = load_images_cache(&path).unwrap();
        // Saved sorted by key.
        assert_eq!(loaded[0].key, "img/pictures/a.png_");
        assert_eq!(loaded[1].key, "img/pictures/b.png_");
        assert_eq!(loaded[0].texts[0].text, "SR");
        assert_eq!(loaded[0].texts[0].translation.as_deref(), Some("Mini Guard"));
        assert_eq!(
            loaded[0].texts[0].font.as_deref(),
            Some("mplus-1m-regular.woff")
        );
        assert_eq!(loaded[0].texts[0].fill_color.as_deref(), Some("#ffd166"));
        assert_eq!(loaded[0].texts[0].outline_color.as_deref(), Some("none"));
        assert_eq!(loaded[0].texts[0].ai_fill_color.as_deref(), Some("#efefef"));
        assert_eq!(loaded[0].texts[0].ai_outline_color.as_deref(), Some("#222222"));
        assert_eq!(loaded[0].texts[0].rotation, Some(12.5));
        assert_eq!(loaded[0].texts[0].ai_rotation, Some(-8.0));
        assert_eq!(
            loaded[0].texts[0].alignment,
            Some(crate::ocr::ImageTextAlign::Right)
        );
        assert_eq!(loaded[0].exclude[0].x1, 3.0);
        assert_eq!(loaded[1].include[0].y1, 40.0);

        assert!(load_images_cache(&root.join("missing.jsonl"))
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn images_jsonl_accepts_old_records_and_translations() {
        let root = temp_root("cache-old");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("Images.jsonl");
        let old_header = r#"{"version":1,"kind":"images","count":1}"#;
        let old_record = r#"{"key":"img/pictures/a.png_","include":[{"x0":100.0,"y0":200.0,"x1":300.0,"y1":400.0}],"texts":[{"text":"SR","x0":10.0,"y0":20.0,"x1":30.0,"y1":40.0}]}"#;
        std::fs::write(&path, format!("{old_header}\n{old_record}\n")).unwrap();
        let loaded = load_images_cache(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].include[0].name.is_empty());
        assert_eq!(
            loaded[0].include[0].pixel_rect(1000, 1000),
            (100, 200, 300, 400)
        );
        assert!(loaded[0].texts[0].translation.is_none());

        let mut records = loaded;
        records[0].include[0].name = "badge".into();
        records[0].texts[0].translation = Some("SR".into());
        save_images_cache(&path, &mut records).unwrap();
        let loaded = load_images_cache(&path).unwrap();
        assert_eq!(loaded[0].include[0].name, "badge");
        assert_eq!(
            loaded[0].texts[0].translation.as_deref(),
            Some("SR")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_view_preview_blocks_hidden_pixels() {
        let root = temp_root("ai-view");
        let pics = root.join("img/pictures");
        std::fs::create_dir_all(&pics).unwrap();
        let mut img = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 50, 50, 255]));
        for y in 20..40 {
            for x in 20..40 {
                img.put_pixel(x, y, image::Rgba([10, 240, 10, 255]));
            }
        }
        let src = pics.join("test.png");
        image::DynamicImage::ImageRgba8(img).save(&src).unwrap();
        let mask = ImageMaskRegion {
            x0: 200.0,
            y0: 200.0,
            x1: 400.0,
            y1: 400.0,
            name: String::new(),
        };
        let path = ai_view_preview(&root, "img/pictures/test.png", &[mask]).unwrap();
        let seen = image::open(&path).unwrap().to_rgba8();
        assert_eq!(seen.get_pixel(25, 25).0, [96, 96, 96, 255]);
        assert_eq!(seen.get_pixel(5, 5).0, [200, 50, 50, 255]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
