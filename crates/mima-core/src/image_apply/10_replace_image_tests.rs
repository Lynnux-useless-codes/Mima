#[cfg(test)]
mod replace_image_tests {
    use super::*;
    use image::GenericImageView;
    use serde_json::Value;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-replace-image-{tag}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn insert_asar_file(node: &mut Value, parts: &[&str], size: usize, offset: u64) {
        if parts.len() == 1 {
            if node.get("files").is_none() {
                node["files"] = serde_json::json!({});
            }
            node["files"][parts[0]] =
                serde_json::json!({"size": size, "offset": offset.to_string()});
            return;
        }
        if node.get("files").is_none() {
            node["files"] = serde_json::json!({});
        }
        let files = node["files"].as_object_mut().unwrap();
        if !files.contains_key(parts[0]) {
            files.insert(parts[0].to_string(), serde_json::json!({"files": {}}));
        }
        let child = files.get_mut(parts[0]).unwrap();
        insert_asar_file(child, &parts[1..], size, offset);
    }

    fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut header = serde_json::json!({"files": {}});
        let mut data = Vec::new();
        for (path, bytes) in files {
            let parts: Vec<&str> = path.split('/').collect();
            insert_asar_file(&mut header, &parts, bytes.len(), data.len() as u64);
            data.extend_from_slice(bytes);
        }
        let json = serde_json::to_vec(&header).unwrap();
        let padded = (8 + json.len() + 3) & !3;
        let header_size = padded as u32;
        let mut out = Vec::new();
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&(header_size - 4).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        out.resize(8 + padded, 0);
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn replaces_asar_and_loose_images_with_backup_and_undo() {
        let root = temp_dir("asar");
        let backup = temp_dir("backup");
        std::fs::create_dir_all(root.join("resources")).unwrap();
        let old = png_bytes(4, 4, [255, 0, 0, 255]);
        // Deliberately larger replacement: Mima must resize it back to 4x4.
        let new = png_bytes(8, 6, [0, 255, 0, 255]);
        let archive_path = "resources/app.asar/data/fgimage/default/logo.png";
        std::fs::write(
            root.join("resources/app.asar"),
            build_asar(&[
                ("data/fgimage/default/logo.png", &old),
                ("data/scenario/first.ks", b"Hello\n"),
            ]),
        )
        .unwrap();
        let report =
            replace_image_asset(&root, archive_path, &new, &backup).unwrap();
        assert_eq!(report.applied, 1);
        let replaced =
            crate::tyrano::read_archive_entry_bytes(&root, archive_path).unwrap();
        let replaced_img = image::load_from_memory(&replaced).unwrap();
        assert_eq!(replaced_img.dimensions(), (4, 4));
        assert!(crate::apply::applied_files(&backup).contains(&format!("root:{archive_path}")));
        crate::apply::undo_file_rpgm(&root, &backup, &format!("root:{archive_path}"))
            .unwrap();
        assert_eq!(
            crate::tyrano::read_archive_entry_bytes(&root, archive_path).unwrap(),
            old
        );

        let loose = root.join("img/pictures/banner.png");
        std::fs::create_dir_all(loose.parent().unwrap()).unwrap();
        std::fs::write(&loose, &old).unwrap();
        replace_image_asset(&root, "img/pictures/banner.png", &new, &backup).unwrap();
        let loose_img = image::load_from_memory(&std::fs::read(&loose).unwrap()).unwrap();
        assert_eq!(loose_img.dimensions(), (4, 4));
        crate::apply::undo_file_rpgm(&root, &backup, "root:img/pictures/banner.png")
            .unwrap();
        assert_eq!(std::fs::read(&loose).unwrap(), old);

        // Invalid replacement bytes must not touch the asset.
        std::fs::write(&loose, &old).unwrap();
        assert!(replace_image_asset(
            &root,
            "img/pictures/banner.png",
            b"not an image",
            &backup
        )
        .is_err());
        assert_eq!(std::fs::read(&loose).unwrap(), old);

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
