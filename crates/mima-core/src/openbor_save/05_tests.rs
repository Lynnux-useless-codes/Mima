#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openbor_level_save_synthetic_roundtrip_and_edit() {
        let mut buf = vec![0u8; SAVELEVEL_SIZE];
        write_fixed_string(&mut buf, SL_DNAME, 50, "TEST_SET", "dName").unwrap();
        wr_u32(&mut buf, SL_LEVEL, 12);
        wr_u32(&mut buf, SL_STAGE, 3);
        wr_u32(&mut buf, SL_PLIVES, 2);
        wr_u32(&mut buf, SL_PSCORES, 5000);
        wr_i32(&mut buf, SL_FLAG, 1);
        write_fixed_string(&mut buf, SL_PNAME, 50, "Hero", "pName").unwrap();
        write_fixed_string(&mut buf, SL_SKIPSELECT, 512, "skipselect Hero", "skip").unwrap();
        // Preserve junk after the NUL terminator.
        buf[SL_SKIPSELECT + 15] = b'!';
        assert_eq!(detect(&buf), Some(OpenBorKind::LevelSelect));
        let loaded = load_save(&buf, OpenBorKind::LevelSelect).unwrap();
        assert_eq!(loaded.root["record_0"]["dName"], "TEST_SET");
        assert_eq!(loaded.root["record_0"]["level"], 12);
        assert_eq!(loaded.root["record_0"]["pScores"][0], 5000);
        assert_eq!(loaded.root["record_0"]["pName"][0], "Hero");
        let same = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::LevelSelect,
                original_bytes: buf.clone(),
            },
            &loaded.root,
        )
        .unwrap();
        assert_eq!(same, buf);

        let mut edited = loaded.root.clone();
        edited["record_0"]["pScores"][0] = Value::from(7777);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::LevelSelect,
                original_bytes: buf.clone(),
            },
            &edited,
        )
        .unwrap();
        assert_eq!(rd_u32(&out, SL_PSCORES), 7777);
        assert_eq!(out[SL_SKIPSELECT + 15], b'!');
        let mut expected = buf.clone();
        wr_u32(&mut expected, SL_PSCORES, 7777);
        assert_eq!(out, expected);
    }

    #[test]
    fn openbor_highscore_and_config_edits() {
        let mut hi = vec![0u8; HIGHSCORE_SIZE];
        wr_u32(&mut hi, 0, CV_HIGH_SCORE);
        wr_u32(&mut hi, 4, 1234);
        write_fixed_string(&mut hi, 44, 50, "ACE", "name").unwrap();
        assert_eq!(detect(&hi), Some(OpenBorKind::HighScore));
        let loaded = load_save(&hi, OpenBorKind::HighScore).unwrap();
        assert_eq!(loaded.root["highsc"][0], 1234);
        assert_eq!(loaded.root["hscoren"][0], "ACE");
        let mut root = loaded.root.clone();
        root["highsc"][1] = Value::from(999);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::HighScore,
                original_bytes: hi,
            },
            &root,
        )
        .unwrap();
        assert_eq!(rd_u32(&out, 8), 999);

        let mut cfg = vec![0u8; CONFIG_SIZE];
        wr_u32(&mut cfg, 0, CONFIG_COMPATIBLE_VERSION);
        wr_i32(&mut cfg, 12, 100);
        wr_f32(&mut cfg, 316, 1.5);
        assert_eq!(detect(&cfg), Some(OpenBorKind::Config));
        let loaded = load_save(&cfg, OpenBorKind::Config).unwrap();
        assert_eq!(loaded.root["soundvol"], 100);
        assert_eq!(loaded.root["hwscale"], 1.5);
        let mut root = loaded.root.clone();
        root["soundvol"] = Value::from(55);
        root["hwscale"] = Value::from(2.0);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Config,
                original_bytes: cfg,
            },
            &root,
        )
        .unwrap();
        assert_eq!(rd_i32(&out, 12), 55);
        assert_eq!(rd_f32(&out, 316), 2.0);
    }

    #[test]
    fn openbor_script_preserves_lines_and_updates_values() {
        let text = "void main() {\n\tsetglobalvar(\"a\",1);\n\tsetglobalvar(\"s\",\"hello\");\n\tsetglobalvar(\"f\",130.000000);\n\tsetglobalvar(27,0);\n\tchangemodelproperty(\"Hero\",4,1);\n}\n";
        let bytes = text.as_bytes();
        assert_eq!(detect(bytes), Some(OpenBorKind::Script));
        let loaded = load_save(bytes, OpenBorKind::Script).unwrap();
        assert_eq!(loaded.root["globals"]["a"], 1);
        assert_eq!(loaded.root["globals"]["s"], "hello");
        assert_eq!(loaded.root["globals"]["f"], 130.0);
        assert_eq!(loaded.root["globals"]["[27]"], 0);
        assert_eq!(loaded.root["selectable_models"]["Hero"], true);
        let same = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Script,
                original_bytes: bytes.to_vec(),
            },
            &loaded.root,
        )
        .unwrap();
        assert_eq!(same, bytes);

        let mut root = loaded.root.clone();
        root["globals"]["a"] = Value::from(9);
        root["globals"]["s"] = Value::String("x\n\"y\"".into());
        root["globals"]["f"] = Value::from(2.5);
        root["globals"]["[27]"] = Value::from(4);
        root["globals"]["newG"] = Value::from(77);
        root["selectable_models"]["Hero"] = Value::Bool(false);
        root["selectable_models"]["NewModel"] = Value::Bool(true);
        let out = serialize(
            &OpenBorSaveMeta {
                kind: OpenBorKind::Script,
                original_bytes: bytes.to_vec(),
            },
            &root,
        )
        .unwrap();
        let out_text = String::from_utf8(out.clone()).unwrap();
        assert!(out_text.contains("\tsetglobalvar(\"a\",9);\n"));
        assert!(out_text.contains("\tsetglobalvar(\"s\",\"x\\n\\\"y\\\"\");\n"));
        assert!(out_text.contains("\tsetglobalvar(\"f\",2.500000);\n"));
        assert!(out_text.contains("\tsetglobalvar(27,4);\n"));
        assert!(out_text.contains("\tchangemodelproperty(\"Hero\",4,0);\n"));
        assert!(out_text.contains("\tsetglobalvar(\"newG\",77);\n"));
        assert!(out_text.contains("\tchangemodelproperty(\"NewModel\",4,1);\n"));
        let back = load_save(&out, OpenBorKind::Script).unwrap();
        assert_eq!(back.root, root);
        // Unchanged line for existing float literally kept its 6-decimal text.
        assert!(out_text.contains("setglobalvar(\"f\",2.500000);"));
    }
}
