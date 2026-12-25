#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_malformed_quote_after_linebreak_tag() {
        let source = "「嬉しいです……。[r]";
        let (out, changed) = repair_kag_tags(source, "\"I'm so happy... [r\"");
        assert!(changed);
        assert!(out.ends_with("[r]"), "{out:?}");
        assert!(!out.contains("[r\""), "{out:?}");
        assert_eq!(out.matches('[').count(), out.matches(']').count());
    }

    #[test]
    fn escapes_stray_brackets_when_source_has_no_tags() {
        let source = "「お尻の方、大丈夫そう？」";
        let translation = "\"Are you okay?\",\"2105\":\"The guy [r\",\"2108\":\"scary\"]";
        let (out, changed) = repair_kag_tags(source, translation);
        assert!(changed);
        assert!(!out.contains('['));
        assert!(!out.contains(']'));
        assert!(out.contains('［') || out.contains('］'));
    }

    #[test]
    fn disables_data_xp3_signature_check() {
        let script = "[eval exp=\"tf.debugsys = 'release'\"]\r\nvar fn = [\r\n\tSystem.exeName.substr( System.exePath.length ),\r\n\t'data.xp3',\r\n\t'patch.xp3'\r\n];\r\ncheckSignature(file, publickey, null);\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in script.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let patched = disable_archive_signature_check(&bytes).unwrap();
        let text = String::from_utf16_lossy(
            &patched[2..]
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        );
        assert!(!text.contains("'data.xp3',"));
        assert!(text.contains("'patch.xp3'"));
        assert!(text.contains("checkSignature"));
    }

    #[test]
    fn parses_kag_tags_and_ruby() {
        let line = r#"[vo_mik s="a"][【美樹】]「名前は[ruby_c t="天城" r="あましろ"]です」[pcms]"#;
        let start = message_start(line).unwrap();
        assert!(line[start..].starts_with("「名前は"));
        let expanded = expand_ruby_c(&line[start..]);
        assert!(expanded.contains("天城"));
        assert!(!expanded.contains("ruby_c"));
        assert_eq!(
            keep_tokens(&expanded),
            vec!["[pcms]".to_string()]
        );
    }

    #[test]
    fn extracts_text_attributes() {
        let ks = "[sel02 target=*A text='ファイル構造チェック用インフォ　ON']\r\n";
        let mut out = Vec::new();
        extract_ks_text("k.xp3/a.ks", ks, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].key, "k.xp3/a.ks#L0:text:0");
        assert_eq!(out[0].source, "ファイル構造チェック用インフォ　ON");
    }

    #[test]
    fn replace_nth_text_attr_preserves_quotes() {
        let line = "[ptext text=\"テスト\"]";
        let out = replace_attr(line, 0, "Test \"ok\"").unwrap();
        assert_eq!(out, "[ptext text=\"Test 'ok'\"]");
    }

    #[test]
    fn extracts_eval_name_and_visible_strings_only() {
        let ks = concat!(
            "[eval  exp=\"sf.name_def_chara01 = '美樹'\"]\r\n",
            "[eval exp=\"tf.dialog_text01 = 'タイトルに戻りますか？'\"]\r\n",
            "[eval exp=\"sf.userfont = 'ＭＳ Ｐゴシック'\"]\r\n",
            "[eval exp=\"tf.imagename_ch01_cost01 = '私服1'\"]\r\n",
        );
        let mut out = Vec::new();
        extract_ks_text("k_others.xp3/a.ks", ks, &mut out);
        let keys: Vec<_> = out.iter().map(|s| (s.key.as_str(), s.source.as_str())).collect();
        assert_eq!(
            keys,
            vec![
                ("k_others.xp3/a.ks#L0:expr:0:0", "美樹"),
                ("k_others.xp3/a.ks#L1:expr:0:0", "タイトルに戻りますか？"),
            ]
        );
    }

    #[test]
    fn replaces_eval_string_literal() {
        let line = "[eval  exp=\"sf.name_def_chara01 = '美樹'\"]";
        let out = replace_eval_string(line, 0, 0, "Miki").unwrap();
        assert_eq!(out, "[eval  exp=\"sf.name_def_chara01 = 'Miki'\"]");
        let quoted = "[eval exp=\"f.x = 'A' + f.n\" cond=\"\"]";
        let out = replace_eval_string(quoted, 0, 0, "say \"hi\"").unwrap();
        assert_eq!(
            out,
            "[eval exp=\"f.x = 'say \u{201D}hi\u{201D}' + f.n\" cond=\"\"]"
        );
        // Repair an older apply whose literal already contained raw inner `"`.
        let broken = "[eval exp=\"f.x = 'say \"hi\" now' + f.n\" cond=\"\"]";
        let out = replace_eval_string(broken, 0, 0, "say \"hi\" now").unwrap();
        assert_eq!(
            out,
            "[eval exp=\"f.x = 'say \u{201D}hi\u{201D} now' + f.n\" cond=\"\"]"
        );
    }

    #[test]
    fn detects_and_decrypts_protected_xp3_entries() {
        fn archive(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
            let mut archive = vec![0u8; 0x28];
            archive[..XP3_MAGIC.len()].copy_from_slice(XP3_MAGIC);
            let mut index = Vec::new();
            for (name, flags, plain) in entries {
                let adler = adler32(plain);
                let stored: Vec<u8> = if flags & XP3_ENCRYPTED_FLAG != 0 {
                    let key = ((adler >> 3) & 0xff) as u8;
                    plain.iter().map(|b| b ^ key).collect()
                } else {
                    plain.to_vec()
                };
                let offset = archive.len() as u64;
                archive.extend_from_slice(&stored);
                let mut info = Vec::new();
                info.extend_from_slice(&flags.to_le_bytes());
                info.extend_from_slice(&(plain.len() as u64).to_le_bytes());
                info.extend_from_slice(&(stored.len() as u64).to_le_bytes());
                let units: Vec<u16> = name.encode_utf16().collect();
                info.extend_from_slice(&(units.len() as u16).to_le_bytes());
                for unit in units {
                    info.extend_from_slice(&unit.to_le_bytes());
                }
                let mut body = Vec::new();
                body.extend_from_slice(b"info");
                body.extend_from_slice(&(info.len() as u64).to_le_bytes());
                body.extend_from_slice(&info);
                body.extend_from_slice(b"segm");
                body.extend_from_slice(&XP3_SEGMENT_SIZE.to_le_bytes());
                body.extend_from_slice(&0u32.to_le_bytes());
                body.extend_from_slice(&offset.to_le_bytes());
                body.extend_from_slice(&(plain.len() as u64).to_le_bytes());
                body.extend_from_slice(&(stored.len() as u64).to_le_bytes());
                body.extend_from_slice(b"adlr");
                body.extend_from_slice(&4u64.to_le_bytes());
                body.extend_from_slice(&adler.to_le_bytes());
                index.extend_from_slice(b"File");
                index.extend_from_slice(&(body.len() as u64).to_le_bytes());
                index.extend_from_slice(&body);
            }
            let index_offset = archive.len() as u64;
            archive[0x20..0x28].copy_from_slice(&index_offset.to_le_bytes());
            archive.push(0);
            archive.extend_from_slice(&(index.len() as u64).to_le_bytes());
            archive.extend_from_slice(&index);
            archive
        }

        let dir = std::env::temp_dir().join(format!(
            "mima-protected-xp3-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = b"Warning: Extracting this archive may infringe on author's rights";
        let image = b"\x89PNG\r\n\x1a\nfakeimage";
        let text = "[ptext text=\"テスト\"]\r\n";
        let mut ks = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            ks.extend_from_slice(&unit.to_le_bytes());
        }
        let mut container = vec![0xFE, 0xFE, 0x01, 0xFF, 0xFE];
        for unit in text.encode_utf16() {
            let shifted = unit.wrapping_shl(1);
            let word = (((unit >> 1) ^ shifted) & 0x5555) ^ shifted;
            container.extend_from_slice(&word.to_le_bytes());
        }
        let bytes = archive(&[
            ("$$$ This is a protected archive. $$$.txt", 0, marker),
            ("scenario/test.ks", XP3_ENCRYPTED_FLAG, &container),
            ("image/test.png", XP3_ENCRYPTED_FLAG, image),
        ]);
        std::fs::write(dir.join("data.xp3"), &bytes).unwrap();

        assert_eq!(
            detect_kirikiri_encryption(&dir).as_deref(),
            Some(PROTECTED_XP3_LABEL)
        );
        let table = extract_kirikiri(&dir).unwrap();
        assert_eq!(table.encryption.as_deref(), Some(PROTECTED_XP3_LABEL));
        assert_eq!(table.strings.len(), 1);
        assert_eq!(table.strings[0].key, "data.xp3/scenario/test.ks#L0:text:0");
        assert_eq!(table.strings[0].source, "テスト");
        assert_eq!(
            read_archive_entry_bytes(&dir, "data.xp3/scenario/test.ks").unwrap(),
            ks
        );
        assert_eq!(
            read_archive_entry_bytes(&dir, "data.xp3/image/test.png").unwrap(),
            image
        );
        let changed_image = b"\x89PNG\r\n\x1a\nupdated";
        replace_archive_entry_bytes(&dir, "data.xp3/image/test.png", changed_image)
            .unwrap();
        assert_eq!(
            read_archive_entry_bytes(&dir, "data.xp3/image/test.png").unwrap(),
            changed_image
        );

        // Full Apply path rewrites protected scripts, then Undo restores the
        // exact original archive from backup.
        let backup = dir.join("backup");
        let report = apply_kirikiri(
            &dir,
            &[(
                "data.xp3/scenario/test.ks#L0:text:0".to_string(),
                "再変更".to_string(),
            )],
            &backup,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        let table = extract_kirikiri(&dir).unwrap();
        assert_eq!(table.encryption.as_deref(), Some(PROTECTED_XP3_LABEL));
        assert_eq!(table.strings[0].source, "再変更");
        crate::apply::undo_rpgm(&dir, &backup).unwrap();
        let table = extract_kirikiri(&dir).unwrap();
        assert_eq!(table.strings[0].source, "テスト");

        // Replacing a protected script re-encodes both the inner container and
        // the outer XP3 layer.
        let replacement_text = "[ptext text=\"変更\"]\r\n";
        let mut replacement = vec![0xFF, 0xFE];
        for unit in replacement_text.encode_utf16() {
            replacement.extend_from_slice(&unit.to_le_bytes());
        }
        replace_archive_entry_bytes(
            &dir,
            "data.xp3/scenario/test.ks",
            &replacement,
        )
        .unwrap();
        assert_eq!(
            read_archive_entry_bytes(&dir, "data.xp3/scenario/test.ks").unwrap(),
            replacement
        );
        let table = extract_kirikiri(&dir).unwrap();
        assert_eq!(table.encryption.as_deref(), Some(PROTECTED_XP3_LABEL));
        assert_eq!(table.strings[0].source, "変更");

        let info = inspect_kirikiri_encryption(&dir);
        assert!(info.protected);
        assert_eq!(info.script_cipher_modes, vec![1]);
        let archive = &info.archives[0];
        assert!(archive.readable && archive.protected && archive.marker);
        assert_eq!(archive.entries, 3);
        assert_eq!(archive.protected_entries, 2);
        assert_eq!(archive.protected_scripts, 1);
        assert_eq!(archive.protected_assets, 1);
        assert_eq!(archive.script_cipher_modes, vec![1]);

        let roundtrip = verify_kirikiri_roundtrip(&dir, None).unwrap();
        assert!(roundtrip.ok);
        assert_eq!(roundtrip.protected_entries, 2);
        assert_eq!(roundtrip.script_entries, 1);
        assert_eq!(roundtrip.verified, 2);
        assert_eq!(roundtrip.mismatch_count, 0);
        let one = verify_kirikiri_roundtrip(&dir, Some("data.xp3")).unwrap();
        assert_eq!(one.archives.len(), 1);
        assert!(verify_kirikiri_roundtrip(&dir, Some("missing.xp3")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_uncompressed_xp3_index() {
        let name = "scenario/test.ks";
        let mut info = Vec::new();
        info.extend_from_slice(&0u32.to_le_bytes());
        info.extend_from_slice(&5u64.to_le_bytes());
        info.extend_from_slice(&0u64.to_le_bytes());
        let units: Vec<u16> = name.encode_utf16().collect();
        info.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for unit in units {
            info.extend_from_slice(&unit.to_le_bytes());
        }
        let mut body = Vec::new();
        body.extend_from_slice(b"info");
        body.extend_from_slice(&(info.len() as u64).to_le_bytes());
        body.extend_from_slice(&info);
        body.extend_from_slice(b"segm");
        body.extend_from_slice(&0u64.to_le_bytes());
        let mut idx = Vec::new();
        idx.extend_from_slice(b"File");
        idx.extend_from_slice(&(body.len() as u64).to_le_bytes());
        idx.extend_from_slice(&body);

        let mut archive = vec![0u8; 0x28];
        archive[..XP3_MAGIC.len()].copy_from_slice(XP3_MAGIC);
        archive[0x20..0x28].copy_from_slice(&(0x28u64).to_le_bytes());
        archive.push(0); // uncompressed index flag
        archive.extend_from_slice(&(idx.len() as u64).to_le_bytes());
        archive.extend_from_slice(&idx);

        let len = archive.len() as u64;
        let mut cursor = Cursor::new(archive.as_slice());
        let parsed = parse_xp3(&mut cursor, len).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].name, "scenario/test.ks");
    }
}
