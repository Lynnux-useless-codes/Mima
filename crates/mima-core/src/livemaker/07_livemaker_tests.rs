#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-livemaker-{name}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put_pstring(out: &mut Vec<u8>, text: &str) {
        let bytes = encode_cp932_lossy(text);
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    }

    fn put_lp_empty(out: &mut Vec<u8>) {
        out.extend_from_slice(&0u32.to_le_bytes());
    }

    fn put_lp_str(out: &mut Vec<u8>, text: &str) {
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(1); // OpeDataType::To
        put_pstring(out, "____arg");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(4); // ParamType::Str
        put_pstring(out, text);
    }

    fn put_lp_int(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(1);
        put_pstring(out, "____arg");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(1); // ParamType::Int
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn put_lp_add_array(out: &mut Vec<u8>, text: &str) {
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(0x0b); // OpeDataType::Func
        put_pstring(out, "____1");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.push(66); // OpeFuncType::AddArray
        out.push(0); // Var
        put_pstring(out, "_tmp");
        out.push(4); // Str
        put_pstring(out, text);
    }

    fn push_base_cmd(out: &mut Vec<u8>, cmd_type: u8, line: u32) {
        out.push(cmd_type);
        out.extend_from_slice(&0u32.to_le_bytes()); // Indent
        out.push(0); // Mute
        out.push(0); // NotUpdate
        out.extend_from_slice(&line.to_le_bytes());
    }

    fn push_tp_char(out: &mut Vec<u8>, ch: char) {
        out.push(1); // TWdChar
        out.extend_from_slice(&0u32.to_le_bytes()); // link_name (v102)
        out.extend_from_slice(&0u32.to_le_bytes()); // text_speed
        out.extend_from_slice(&encode_tp_char(ch).unwrap().to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // decorator
    }

    fn build_tpword() -> Vec<u8> {
        let mut body = Vec::new();
        push_tp_char(&mut body, 'こ');
        push_tp_char(&mut body, 'ん');
        body.push(3); // TWdOpeReturn
        body.push(0); // line break
        push_tp_char(&mut body, 'に');
        push_tp_char(&mut body, 'ち');
        push_tp_char(&mut body, 'は');
        body.push(6); // TWdOpeEvent (must survive edits)
        put_pstring(&mut body, "\x01PLAYSND\r\nBGM\\test.ogg\r\nBGM");

        let mut out = Vec::new();
        out.extend_from_slice(b"TpWord102");
        out.extend_from_slice(&0u32.to_le_bytes()); // decorators
        out.extend_from_slice(&(7u32).to_le_bytes()); // body glyphs
        out.extend_from_slice(&body);
        out
    }

    fn build_lsb() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&117u32.to_le_bytes());
        out.push(1);
        out.extend_from_slice(&64u32.to_le_bytes()); // command types
        out.extend_from_slice(&11u32.to_le_bytes()); // param stream bytes
        let mut rows = vec![vec![0u8; 11]; 64];
        rows[24][50 / 8] |= 1 << (50 % 8); // Caption PR_TEXT
        for row in rows {
            out.extend_from_slice(&row);
        }

        let mut cmds = Vec::new();
        // Cmd 0: TextIns with TpWord and four LiveParser args.
        push_base_cmd(&mut cmds, 20, 10);
        let tp = build_tpword();
        cmds.extend_from_slice(&(tp.len() as u32).to_le_bytes());
        cmds.extend_from_slice(&tp);
        for _ in 0..4 {
            put_lp_empty(&mut cmds);
        }
        // Cmd 1: Caption PR_TEXT.
        push_base_cmd(&mut cmds, 24, 20);
        put_lp_str(&mut cmds, "キャンセル");
        // Cmd 2: Calc AddArray choice.
        push_base_cmd(&mut cmds, 14, 30);
        put_lp_add_array(&mut cmds, "今日は休む");
        // Cmd 3: SetProp property 50 dialog caption.
        push_base_cmd(&mut cmds, 18, 40);
        put_lp_empty(&mut cmds);
        put_lp_int(&mut cmds, 50);
        put_lp_str(&mut cmds, "この設定を保存しますか？\r\nあと");

        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&cmds);
        out
    }

    fn build_vff(files: &[(&str, &[u8], u8)]) -> Vec<u8> {
        let names: Vec<Vec<u8>> = files.iter().map(|(n, _, _)| n.as_bytes().to_vec()).collect();
        let raws: Vec<Vec<u8>> = files
            .iter()
            .map(|(_, data, comp)| {
                if *comp == LM_COMP_ZLIB {
                    zlib_compress(data).unwrap()
                } else {
                    data.to_vec()
                }
            })
            .collect();
        let comp_types: Vec<u8> = files.iter().map(|(_, _, c)| *c).collect();
        let unk1s = vec![0u32; files.len()];
        let checksums: Vec<u32> = raws.iter().map(|r| crc32fast::hash(r)).collect();
        let encrypt_flags = vec![0u8; files.len()];
        let dir_size = directory_size(102, &names, names.len());
        let mut offsets = Vec::with_capacity(files.len() + 1);
        let mut cursor = dir_size;
        for raw in &raws {
            offsets.push(cursor);
            cursor += raw.len() as u64;
        }
        offsets.push(cursor);
        let dir = encode_directory(
            102,
            &names,
            &offsets,
            &comp_types,
            &unk1s,
            &checksums,
            &encrypt_flags,
        );
        assert_eq!(dir.len() as u64, dir_size);
        let mut out = dir;
        for raw in raws {
            out.extend_from_slice(&raw);
        }
        out
    }

    #[test]
    fn tpword_roundtrips_byte_exactly() {
        let raw = build_tpword();
        let parsed = parse_tpword(&raw).unwrap();
        assert_eq!(serialize_tpword(&parsed), raw);
        let blocks = tp_text_blocks(&parsed);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "こん\nにちは");
    }

    #[test]
    fn undo_restores_split_archive_parts_as_one_unit() {
        let root = temp_root("split-undo");
        let backup = temp_root("split-backup");
        std::fs::write(root.join("game.dat"), b"new-index").unwrap();
        std::fs::write(root.join("game.001"), b"new-continuation").unwrap();
        std::fs::create_dir_all(backup.join("files")).unwrap();
        std::fs::write(backup.join("files").join("game.dat"), b"old-index").unwrap();
        std::fs::write(backup.join("files").join("game.001"), b"old-continuation").unwrap();
        crate::apply::save_manifest(&backup, &["root:game.dat".to_string()]).unwrap();
        assert_eq!(crate::apply::applied_files(&backup), vec!["root:game.dat"]);
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("game.dat")).unwrap(), b"old-index");
        assert_eq!(std::fs::read(root.join("game.001")).unwrap(), b"old-continuation");
        assert!(!backup.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_applies_and_undoes_livemaker_text() {
        let root = temp_root("apply");
        let backup = temp_root("backup");
        let lsb = build_lsb();
        let keep = b"\x00\x01keep-me\xff";
        let original = build_vff(&[
            ("00000001.lsb", &lsb, LM_COMP_ZLIB),
            ("dir\\keep.bin", keep, LM_COMP_NONE),
        ]);
        let archive_path = root.join("game.dat");
        std::fs::write(&archive_path, &original).unwrap();

        assert_eq!(crate::detect_engine(&root), crate::EngineId::LiveMaker);
        let table = extract_livemaker(&root).unwrap();
        assert_eq!(table.engine, "LiveMaker");
        let texts: Vec<(&str, &str)> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert!(texts.contains(&("game.dat/00000001.lsb#text:0:0", "こん\nにちは")));
        assert!(texts.contains(&("game.dat/00000001.lsb#lit:1:0", "キャンセル")));
        assert!(texts.contains(&("game.dat/00000001.lsb#lit:2:0", "今日は休む")));
        assert!(texts.contains(&("game.dat/00000001.lsb#lit:3:0", "この設定を保存しますか？\nあと")));
        assert_eq!(table.strings.len(), 4);

        let translations = vec![
            ("game.dat/00000001.lsb#text:0:0".to_string(), "Hello\nworld".to_string()),
            ("game.dat/00000001.lsb#lit:1:0".to_string(), "Cancel".to_string()),
            ("game.dat/00000001.lsb#lit:2:0".to_string(), "Rest today".to_string()),
            ("game.dat/00000001.lsb#lit:3:0".to_string(), "Save?\nRevert in ".to_string()),
        ];
        let report = apply_livemaker(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 4);
        assert_eq!(report.files, 1);
        assert!(crate::apply::applied_files(&backup).iter().any(|f| f == "root:game.dat"));

        let archive = LmArchive::open(&archive_path).unwrap();
        let keep_entry = archive.find("dir/keep.bin").unwrap();
        assert_eq!(archive.read_entry(keep_entry).unwrap(), keep);
        let main = archive.find("00000001.lsb").unwrap();
        let new_bytes = archive.read_entry(main).unwrap();
        let parsed = parse_lsb(&new_bytes).unwrap();
        assert_eq!(tp_text_blocks(&parsed.tp_words[0].tp)[0].text, "Hello\nworld");
        assert!(parsed.tp_words[0].tp.body.iter().any(|g| matches!(
            &g.kind,
            LmGlyphKind::Event { event } if decode_cp932(event).starts_with("\x01PLAYSND")
        )));
        assert!(parsed
            .lit_slots
            .iter()
            .any(|s| s.kind == LmLitKind::PrText && s.text == "Cancel"));
        assert!(parsed
            .lit_slots
            .iter()
            .any(|s| s.kind == LmLitKind::CalcChoice && s.text == "Rest today"));
        assert!(parsed
            .lit_slots
            .iter()
            .any(|s| s.kind == LmLitKind::SetPropText && s.text == "Save?\r\nRevert in "));

        let again = apply_livemaker(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&archive_path).unwrap(), original);
        assert!(!backup.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
