#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tjs_roundtrip_matches_original_text() {
        let text = "(const) %[\r\n \"a\" => 1,\r\n \"b\" => (const) [\r\n  2,\r\n  (const) %[\r\n   \"x\" => void,\r\n   \"s\" => \"he said \\\"hi\\\" and \\'ok\\'\"\r\n  ]\r\n ],\r\n \"empty\" => (const) [\r\n ],\r\n \"obj\" => (const) %[\r\n ]\r\n]";
        let value = parse_tjs(text).unwrap();
        let style = KiriKiriStyle {
            crlf: true,
            indent: 1,
            trailing_newline: false,
        };
        assert_eq!(serialize_tjs(&value, &style), text);
    }

    #[test]
    fn ksd_encode_decode_roundtrip() {
        let root: Value = serde_json::from_str(
            r#"{"schemaVersion":2,"nested":{"x":1,"list":[1,2,{"flag":true}]},"empty":[]}"#,
        )
        .unwrap();
        let style = KiriKiriStyle::default();
        let encoded = encode(&root, &style).unwrap();
        assert!(is_kirikiri_save(&encoded));
        let (decoded, detected) = decode(&encoded).unwrap();
        assert_eq!(decoded, root);
        assert_eq!(detected, style);
        assert_eq!(encode(&decoded, &detected).unwrap(), encoded);
    }

    #[test]
    fn ksd_edit_roundtrip_preserves_void_and_escapes() {
        let root: Value = serde_json::from_str(
            r#"{"name":"it's \"quoted\"","n":-1,"f":50.0,"nothing":null,"nested":{"ok":true}}"#,
        )
        .unwrap();
        let style = KiriKiriStyle::default();
        let bytes = encode(&root, &style).unwrap();
        let (mut decoded, detected) = decode(&bytes).unwrap();
        assert_eq!(detected, style);
        assert_eq!(decoded, root);
        crate::savefile::apply_save_edits(
            &mut decoded,
            &[(vec![crate::savefile::SaveKey::Key("n".into())], crate::savefile::SaveEdit::Int(42))],
        )
        .unwrap();
        let bytes2 = encode(&decoded, &detected).unwrap();
        let (again, _) = decode(&bytes2).unwrap();
        assert_eq!(again.get("n").and_then(|v| v.as_i64()), Some(42));
        assert!(matches!(again.get("nothing"), Some(Value::Null)));
    }
}
