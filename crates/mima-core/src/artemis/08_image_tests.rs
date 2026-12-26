#[cfg(test)]
mod image_tests {
    use super::tests::{build_pf8, temp_root};
    use super::*;
    use image::GenericImageView;

    fn png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn scans_previews_replaces_and_undoes_pf8_images() {
        let root = temp_root("images");
        let backup = temp_root("images-backup");
        let old = png_bytes(16, 8, [255, 0, 0, 255]);
        let new = png_bytes(32, 16, [0, 255, 0, 255]);
        let main = build_pf8(
            &[
                ("image/sys/logo.png", &old),
                ("font/test.otf", b"not-a-real-font"),
                ("script/test.ast", b"ast = { text = {} }"),
            ],
            true,
        );
        let second = build_pf8(&[("image/ev/bg.png", &old)], true);
        let main_path = root.join("Toshishita.pfs");
        let second_path = root.join("Toshishita.pfs.000");
        std::fs::write(&main_path, &main).unwrap();
        std::fs::write(&second_path, &second).unwrap();

        let assets = crate::images::scan_image_assets(&root);
        let paths: Vec<&str> = assets.iter().map(|a| a.rel_path.as_str()).collect();
        assert!(paths.contains(&"Toshishita.pfs/image/sys/logo.png"));
        assert!(paths.contains(&"Toshishita.pfs.000/image/ev/bg.png"));
        assert_eq!(scan_pf8_font_entries(&root).len(), 1);

        let rel = "Toshishita.pfs/image/sys/logo.png";
        let preview = crate::images::load_image_preview(&root, rel).unwrap();
        assert_eq!(preview.width, Some(16));
        assert_eq!(preview.height, Some(8));
        assert_eq!(preview.format, "PNG");

        let report = crate::replace_image_asset(&root, rel, &new, &backup).unwrap();
        assert_eq!(report.applied, 1);
        let replaced = read_archive_entry_bytes(&root, rel).unwrap();
        let img = image::load_from_memory(&replaced).unwrap();
        assert_eq!(img.dimensions(), (16, 8));
        assert_eq!(img.get_pixel(0, 0).0, [0, 255, 0, 255]);
        assert!(crate::apply::applied_files(&backup).contains(&format!("root:{rel}")));

        let second_rel = "Toshishita.pfs.000/image/ev/bg.png";
        crate::replace_image_asset(&root, second_rel, &new, &backup).unwrap();
        assert!(read_archive_entry_bytes(&root, second_rel).unwrap() != old);

        // Full Undo batches embedded restores per archive and restores both
        // original archive files byte-for-byte.
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&main_path).unwrap(), main);
        assert_eq!(std::fs::read(&second_path).unwrap(), second);
        assert!(!backup.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
