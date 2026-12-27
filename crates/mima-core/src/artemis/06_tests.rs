#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-artemis-{name}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(super) fn build_pf8(files: &[(&str, &[u8])], encrypted: bool) -> Vec<u8> {
        let trailer = [0xAA, 0, 0, 0, 0x55, 0, 0, 0];
        let records_len: usize = 4 + files.iter().map(|(n, _)| 4 + n.len() + 12).sum::<usize>();
        let index_len = records_len + trailer.len();
        let data_start = 7 + index_len;
        let mut offsets = Vec::with_capacity(files.len());
        let mut cursor = data_start;
        for (_, data) in files {
            offsets.push(cursor as u32);
            cursor += data.len();
        }
        let mut index = Vec::with_capacity(index_len);
        index.extend_from_slice(&(files.len() as u32).to_le_bytes());
        for (i, (name, data)) in files.iter().enumerate() {
            index.extend_from_slice(&(name.len() as u32).to_le_bytes());
            index.extend_from_slice(name.as_bytes());
            index.extend_from_slice(&[0u8; 4]);
            index.extend_from_slice(&offsets[i].to_le_bytes());
            index.extend_from_slice(&(data.len() as u32).to_le_bytes());
        }
        index.extend_from_slice(&trailer);
        assert_eq!(index.len(), index_len);
        let key = if encrypted { sha1(&index) } else { [0u8; 20] };
        let mut out = Vec::with_capacity(cursor);
        out.extend_from_slice(b"pf");
        out.push(if encrypted { b'8' } else { b'6' });
        out.extend_from_slice(&(index_len as u32).to_le_bytes());
        out.extend_from_slice(&index);
        for (_, data) in files {
            if encrypted {
                out.extend(data.iter().enumerate().map(|(i, b)| b ^ key[i % 20]));
            } else {
                out.extend_from_slice(data);
            }
        }
        out
    }

    fn build_pf8_with_gaps(
        files: &[(&str, &[u8])],
        encrypted: bool,
        gaps: &[&[u8]],
    ) -> Vec<u8> {
        assert_eq!(gaps.len(), files.len() + 1);
        let trailer = [0xAA, 0, 0, 0, 0x55, 0, 0, 0];
        let records_len: usize = 4 + files.iter().map(|(n, _)| 4 + n.len() + 12).sum::<usize>();
        let index_len = records_len + trailer.len();
        let mut cursor = 7 + index_len;
        let mut offsets = Vec::with_capacity(files.len());
        for (i, (_, data)) in files.iter().enumerate() {
            cursor += gaps[i].len();
            offsets.push(cursor as u32);
            cursor += data.len();
        }
        let mut index = Vec::with_capacity(index_len);
        index.extend_from_slice(&(files.len() as u32).to_le_bytes());
        for (i, (name, data)) in files.iter().enumerate() {
            index.extend_from_slice(&(name.len() as u32).to_le_bytes());
            index.extend_from_slice(name.as_bytes());
            index.extend_from_slice(&[0u8; 4]);
            index.extend_from_slice(&offsets[i].to_le_bytes());
            index.extend_from_slice(&(data.len() as u32).to_le_bytes());
        }
        index.extend_from_slice(&trailer);
        let key = if encrypted { sha1(&index) } else { [0u8; 20] };
        let mut out = Vec::new();
        out.extend_from_slice(b"pf");
        out.push(if encrypted { b'8' } else { b'6' });
        out.extend_from_slice(&(index_len as u32).to_le_bytes());
        out.extend_from_slice(&index);
        for (i, (_, data)) in files.iter().enumerate() {
            out.extend_from_slice(gaps[i]);
            if encrypted {
                out.extend(data.iter().enumerate().map(|(j, b)| b ^ key[j % 20]));
            } else {
                out.extend_from_slice(data);
            }
        }
        out.extend_from_slice(gaps[files.len()]);
        out
    }

    fn ast_source() -> String {
        let lf = "ast = {\n\t{\n\t\t{\"text\"},\n\t\tcrc=\"x\",\n\t},\n\ttext={\n\t\t[1]={\n\t\t\tname={name=\"絢音\"},\n\t\t\tja={\n\t\t\t\t{\n\t\t\t\t\t\"「こんにちは」\",\n\t\t\t\t},\n\t\t\t\t{\n\t\t\t\t\t[[『おはよう』]],\n\t\t\t\t},\n\t\t\t},\n\t\t},\n\t\t[2]={\n\t\t\tselect={\n\t\t\t\tja={\n\t\t\t\t\t\"はい\",\n\t\t\t\t\t\"いいえ\",\n\t\t\t\t},\n\t\t\t},\n\t\t},\n\t\t[3]={\n\t\t\tname={name=\"祐亮\"},\n\t\t\tja={\n\t\t\t\t{\n\t\t\t\t\t\"さようなら\",\n\t\t\t\t},\n\t\t\t},\n\t\t},\n\t\t[4]={\n\t\t\tname={name=\"絢音\"},\n\t\t\tja={\n\t\t\t\t{\n\t\t\t\t\t\"またね\",\n\t\t\t\t},\n\t\t\t},\n\t\t},\n\t},\n\tlabel={\n\t},\n}\n";
        lf.replace('\n', "\r\n")
    }

    fn tbl_source() -> &'static str {
        "lang = {\r\n\ttitle = \"タイトル\",\r\n\thint = \"[num]を保存\",\r\n\t[\"絢音\"] = \"キーは翻訳しない\",\r\n}\r\n"
    }

    fn lua_source() -> &'static str {
        "local x = \"ゲームを終了しますか？\"\r\nif mode == \"停止\" then\r\n\tmessage(\"通知\", \"未読です\")\r\nend\r\ntags[\"タイトル\"] = \"表示\"\r\n"
    }

    fn source_key(table: &StringTable, source: &str) -> String {
        table
            .strings
            .iter()
            .find(|s| s.source == source)
            .unwrap_or_else(|| panic!("missing source {source:?}"))
            .key
            .clone()
    }

    fn token_values(src: &str) -> Vec<String> {
        lex_lua(src)
            .strings
            .into_iter()
            .map(|s| s.value)
            .collect()
    }

    #[test]
    fn extracts_applies_reapplies_and_undoes_split_artemis_game() {
        let root = temp_root("apply");
        let backup = temp_root("backup");
        let ast = ast_source();
        let keep = b"\x00\x01keep-me\xff";
        let main_archive = build_pf8(
            &[
                ("script\\test.ast", ast.as_bytes()),
                ("system\\table\\list_windows_ja.tbl", tbl_source().as_bytes()),
                ("system\\adv\\adv.lua", lua_source().as_bytes()),
                ("extra\\keep.bin", keep),
            ],
            true,
        );
        let image_archive = build_pf8(&[("image\\scene.png", b"\x89PNG\r\n\x1a\nfake")], true);
        let main_path = root.join("Toshishita.pfs");
        let second_path = root.join("Toshishita.pfs.000");
        std::fs::write(&main_path, &main_archive).unwrap();
        std::fs::write(&second_path, &image_archive).unwrap();

        assert_eq!(crate::detect_engine(&root), crate::EngineId::Artemis);
        let table = extract_artemis(&root).unwrap();
        assert_eq!(table.engine, "Artemis");
        let sources: Vec<&str> = table.strings.iter().map(|s| s.source.as_str()).collect();
        assert!(sources.contains(&"「こんにちは」"));
        assert!(sources.contains(&"『おはよう』"));
        assert!(sources.contains(&"はい"));
        assert!(sources.contains(&"いいえ"));
        assert!(sources.contains(&"またね"));
        assert!(sources.contains(&"絢音"));
        assert!(sources.contains(&"祐亮"));
        assert!(sources.contains(&"タイトル"));
        assert!(sources.contains(&"[num]を保存"));
        assert!(sources.contains(&"ゲームを終了しますか？"));
        assert!(sources.contains(&"通知"));
        assert!(sources.contains(&"未読です"));
        assert!(sources.contains(&"表示"));
        // Speaker names are deduplicated game-wide; internal logic strings and
        // table keys are not extracted.
        assert_eq!(sources.iter().filter(|s| **s == "絢音").count(), 1);
        assert!(!sources.contains(&"停止"));
        assert!(!sources.contains(&"adv reset"));
        assert!(sources.contains(&"キーは翻訳しない"));
        let hello = table
            .strings
            .iter()
            .find(|s| s.source == "「こんにちは」")
            .unwrap();
        assert_eq!(hello.speaker.as_deref(), Some("絢音"));
        let choice = table
            .strings
            .iter()
            .find(|s| s.source == "はい")
            .unwrap();
        assert_eq!(choice.speaker, None);

        let name_key = source_key(&table, "絢音");
        let second_name_key = source_key(&table, "祐亮");
        let translations = vec![
            (source_key(&table, "「こんにちは」"), "Hello".to_string()),
            (source_key(&table, "『おはよう』"), "Good morning".to_string()),
            (source_key(&table, "はい"), "Yes".to_string()),
            (source_key(&table, "またね"), "See you".to_string()),
            (name_key.clone(), "Ayane".to_string()),
            (second_name_key.clone(), "Yusuke".to_string()),
            (source_key(&table, "タイトル"), "Title".to_string()),
            (source_key(&table, "ゲームを終了しますか？"), "Quit?".to_string()),
            (source_key(&table, "通知"), "Notice".to_string()),
            (source_key(&table, "未読です"), "Unread".to_string()),
        ];
        let report = apply_artemis(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 10);
        assert_eq!(report.files, 1);
        assert_eq!(
            crate::apply::applied_files(&backup),
            vec!["root:Toshishita.pfs"]
        );
        assert_eq!(std::fs::read(&second_path).unwrap(), image_archive);

        let archive = Pf8Archive::open(&main_path).unwrap();
        let keep_entry = archive.find("extra/keep.bin").unwrap();
        assert_eq!(archive.read_entry(keep_entry).unwrap(), keep);
        let ast_entry = archive.find("script/test.ast").unwrap();
        let new_ast = String::from_utf8(archive.read_entry(ast_entry).unwrap()).unwrap();
        assert!(new_ast.contains("\r\n"));
        let values = token_values(&new_ast);
        assert!(values.contains(&"Hello".to_string()));
        assert!(values.contains(&"Good morning".to_string()));
        assert!(values.contains(&"Yes".to_string()));
        assert!(values.contains(&"See you".to_string()));
        assert_eq!(values.iter().filter(|v| *v == "Ayane").count(), 2);
        assert!(!values.contains(&"絢音".to_string()));
        assert!(!values.contains(&"祐亮".to_string()));

        let tbl_entry = archive.find("system/table/list_windows_ja.tbl").unwrap();
        let new_tbl = String::from_utf8(archive.read_entry(tbl_entry).unwrap()).unwrap();
        assert!(new_tbl.contains("\"Title\""));
        assert!(new_tbl.contains("[\"絢音\"]"));
        assert!(new_tbl.contains("\"キーは翻訳しない\""));

        let lua_entry = archive.find("system/adv/adv.lua").unwrap();
        let new_lua = String::from_utf8(archive.read_entry(lua_entry).unwrap()).unwrap();
        assert!(new_lua.contains("\"Quit?\""));
        assert!(new_lua.contains("if mode == \"停止\""));
        assert!(new_lua.contains("message(\"Notice\", \"Unread\")"));
        assert!(new_lua.contains("tags[\"タイトル\"] = \"表示\""));

        // Re-applying identical translations is a no-op.
        let again = apply_artemis(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(again.files, 0);

        // Updating a translation after Apply also updates all shared name
        // occurrences and the canonical name token.
        let updated = vec![
            (source_key(&table, "「こんにちは」"), "Hello again".to_string()),
            (name_key, "Ayane2".to_string()),
        ];
        let changed = apply_artemis(&root, &updated, &backup).unwrap();
        assert_eq!(changed.applied, 2);
        let archive = Pf8Archive::open(&main_path).unwrap();
        let new_ast = String::from_utf8(
            archive.read_entry(archive.find("script/test.ast").unwrap()).unwrap(),
        )
        .unwrap();
        let values = token_values(&new_ast);
        assert!(values.contains(&"Hello again".to_string()));
        assert_eq!(values.iter().filter(|v| *v == "Ayane2").count(), 2);
        assert!(!values.contains(&"Ayane".to_string()));

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&main_path).unwrap(), main_archive);
        assert_eq!(std::fs::read(&second_path).unwrap(), image_archive);
        assert!(!backup.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pf8_rewrite_preserves_unreferenced_gaps() {
        let dir = temp_root("gaps");
        let path = dir.join("game.pfs");
        let original = build_pf8_with_gaps(
            &[
                ("a.txt", "こんにちは".as_bytes()),
                ("b.txt", "さようなら".as_bytes()),
            ],
            true,
            &[b"", b"MID-GAP-BYTES", b"TAIL-GAP"],
        );
        std::fs::write(&path, &original).unwrap();
        let archive = Pf8Archive::open(&path).unwrap();
        let mut replacements = HashMap::new();
        replacements.insert("a.txt".to_string(), b"longer replacement payload".to_vec());
        rewrite_pf8(&archive, &replacements).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(raw.windows(b"MID-GAP-BYTES".len()).any(|w| w == b"MID-GAP-BYTES"));
        assert!(raw.windows(b"TAIL-GAP".len()).any(|w| w == b"TAIL-GAP"));
        let reopened = Pf8Archive::open(&path).unwrap();
        assert_eq!(
            reopened.read_entry(reopened.find("a.txt").unwrap()).unwrap(),
            b"longer replacement payload"
        );
        assert_eq!(
            reopened.read_entry(reopened.find("b.txt").unwrap()).unwrap(),
            "さようなら".as_bytes()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pf8_rewrite_reencrypts_untouched_entries_with_new_key() {
        let dir = temp_root("rewrite");
        let archive_path = dir.join("game.pfs");
        let original = build_pf8(
            &[
                ("a.txt", "こんにちは".as_bytes()),
                ("b.bin", b"\x00\x01\x02untouched\xff"),
            ],
            true,
        );
        std::fs::write(&archive_path, &original).unwrap();
        let archive = Pf8Archive::open(&archive_path).unwrap();
        let mut replacements = HashMap::new();
        replacements.insert("a.txt".to_string(), "A much longer translated string".as_bytes().to_vec());
        rewrite_pf8(&archive, &replacements).unwrap();

        let rewritten = Pf8Archive::open(&archive_path).unwrap();
        assert_eq!(
            rewritten
                .read_entry(rewritten.find("a.txt").unwrap())
                .unwrap(),
            b"A much longer translated string"
        );
        assert_eq!(
            rewritten
                .read_entry(rewritten.find("b.bin").unwrap())
                .unwrap(),
            b"\x00\x01\x02untouched\xff"
        );
        // The directory trailer is preserved byte-for-byte.
        assert_eq!(rewritten.trailer, archive.trailer);
        // Unencrypted PF6 archives are supported read/rewrite too.
        let pf6_path = dir.join("legacy.pfs");
        let pf6 = build_pf8(&[("a.txt", "こんにちは".as_bytes())], false);
        std::fs::write(&pf6_path, &pf6).unwrap();
        let pf6_archive = Pf8Archive::open(&pf6_path).unwrap();
        assert!(!pf6_archive.encrypted);
        let mut repl = HashMap::new();
        repl.insert("a.txt".to_string(), b"hello".to_vec());
        rewrite_pf8(&pf6_archive, &repl).unwrap();
        let reopened = Pf8Archive::open(&pf6_path).unwrap();
        assert_eq!(
            reopened
                .read_entry(reopened.find("a.txt").unwrap())
                .unwrap(),
            b"hello"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
