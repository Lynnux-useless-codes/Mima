#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_quoted_strings_and_templates_skips_comments() {
        let src = r#"
            // "not this"
            /* 'nor this' */
            var a = "はい";
            var b = 'いいえ';
            var c = `テンプレート`;
            var d = "line\nbreak";
            var e = `習得した${this._tab.name}スキルはありません`;
            var f = `装備中（${SET_LABELS[this._set]}）:`;
        "#;
        let values: Vec<String> = literals(src).into_iter().map(|l| l.value).collect();
        assert_eq!(
            values,
            vec![
                "はい",
                "いいえ",
                "テンプレート",
                "line\nbreak",
                "習得した${this._tab.name}スキルはありません",
                "装備中（${SET_LABELS[this._set]}）:",
            ]
        );
        assert_eq!(
            template_expressions("習得した${this._tab.name}スキルはありません"),
            vec!["${this._tab.name}"]
        );
        assert_eq!(
            template_expressions("装備中（${SET_LABELS[this._set]}）:"),
            vec!["${SET_LABELS[this._set]}"]
        );
    }

    #[test]
    fn round_trips_escapes() {
        let src = "\"say \\\"hi\\\"\\n\"";
        let (value, end) = parse(src.as_bytes(), 0).unwrap();
        assert_eq!(value, "say \"hi\"\n");
        assert_eq!(end, src.len());
        let out = format!("\"{}\"", escape(&value, '"'));
        assert_eq!(out, src);
    }
}
