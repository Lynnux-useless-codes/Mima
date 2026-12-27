fn strip_js_line_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        let len = ch.len_utf8();
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
        } else if ch == '/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
        i += len;
    }
    line
}

fn extract_tyrano_js_line(
    label: &str,
    line_idx: usize,
    line: &str,
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.contains("console.")
        || trimmed.starts_with("throw ")
    {
        return;
    }
    let code = strip_js_line_comment(line);
    for (lit_idx, lit) in crate::kirikiri::scan_tjs_literals(code).into_iter().enumerate() {
        if !extractable_text(&lit.value) {
            continue;
        }
        let value = lit
            .value
            .replace("\r\n", " ")
            .replace('\n', " ")
            .replace('\r', " ");
        push_tyrano_string(
            out,
            seen,
            format!("{label}#L{line_idx}:js:{lit_idx}"),
            value,
            None,
        );
    }
}
