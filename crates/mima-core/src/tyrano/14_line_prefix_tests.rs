#[cfg(test)]
mod line_prefix_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-prefix-{name}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_fixture(root: &Path, ks: &str) {
        let dir = root.join("data").join("scenario");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ks"), ks).unwrap();
    }

    #[test]
    fn escapes_translations_that_start_with_tyrano_syntax() {
        let root = temp_root("escape");
        let backup = temp_root("escape-backup");
        let ks = concat!(
            "\u{3000}……ガチャ。\n",
            "※入手したアイテムは2つまで装備できる\n",
            "\u{3000}……注意。\n",
            "\u{3000}……告知。\n",
            "\u{3000}……注釈。\n",
            "\u{3000}……スラッシュ。\n",
            "\u{3000}……閉じ。\n",
            "[emb exp=\"f.name\"]テストです。\n",
        );
        write_fixture(&root, ks);
        let table = extract_tyrano(&root).unwrap();
        let keys: Vec<String> = table.strings.iter().map(|s| s.key.clone()).collect();
        assert_eq!(keys.len(), 8, "{keys:?}");
        let translations = vec![
            (keys[0].clone(), "*Click.*".to_string()),
            (keys[1].clone(), "* You can equip up to two items".to_string()),
            (keys[2].clone(), "#Heading".to_string()),
            (keys[3].clone(), "@home".to_string()),
            (keys[4].clone(), "; note".to_string()),
            (keys[5].clone(), "/*".to_string()),
            (keys[6].clone(), "*/".to_string()),
            (keys[7].clone(), "[emb exp=\"f.name\"]It is a test.".to_string()),
        ];
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 8);
        let path = root.join("data").join("scenario").join("a.ks");
        let out = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            out,
            concat!(
                "\u{3000}_*Click.*\n",
                "_* You can equip up to two items\n",
                "\u{3000}_#Heading\n",
                "\u{3000}_@home\n",
                "\u{3000}_; note\n",
                "\u{3000}_/*\n",
                "\u{3000}_*/\n",
                "[emb exp=\"f.name\"]It is a test.\n",
            )
        );
        // Re-applying the same translations is idempotent.
        apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), out);
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ks);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
