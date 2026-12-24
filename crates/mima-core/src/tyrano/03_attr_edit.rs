fn replace_attr_named(
    line: &str,
    attr_name: &str,
    ordinal: usize,
    replacement: &str,
    fit: &TyranoFit,
) -> Option<String> {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                let attrs = crate::kirikiri::parse_tag_attrs(tag);
                let matching: Vec<_> = attrs
                    .iter()
                    .filter(|a| a.name == attr_name && a.literal)
                    .collect();
                if ordinal >= count && ordinal < count + matching.len() {
                    let attr = matching[ordinal - count];
                    let safe = crate::kirikiri::sanitize_attr_translation(
                        replacement,
                        attr.quote,
                    )
                    // Tyrano's scenario parser finds `]` without quote
                    // awareness; brackets in a value would end the tag early
                    // and corrupt the line.
                    .replace('[', "［")
                    .replace(']', "］");
                    let tag_name = tag
                        .strip_prefix('[')
                        .unwrap_or(tag)
                        .split(|c: char| c.is_whitespace() || c == ']')
                        .next()
                        .unwrap_or("");
                    let new_size = if attr_name == "text"
                        && matches!(tag_name, "ptext" | "mtext")
                    {
                        fit.fit_ptext_size(tag, &attr.value, replacement)
                    } else {
                        None
                    };
                    let mut edits: Vec<(usize, usize, String)> =
                        vec![(attr.value_start, attr.value_end, safe)];
                    if let Some(size) = new_size {
                        if let Some(size_attr) =
                            attrs.iter().find(|a| a.name == "size")
                        {
                            edits.push((
                                size_attr.value_start,
                                size_attr.value_end,
                                size.to_string(),
                            ));
                        } else {
                            edits.push((
                                tag.len() - 1,
                                tag.len() - 1,
                                format!(" size={size}"),
                            ));
                        }
                    }
                    edits.sort_by(|a, b| b.0.cmp(&a.0));
                    let mut new_tag = tag.to_string();
                    for (start, end, value) in edits {
                        new_tag.replace_range(start..end, &value);
                    }
                    let mut out =
                        String::with_capacity(line.len() + new_tag.len());
                    out.push_str(&line[..pos]);
                    out.push_str(&new_tag);
                    out.push_str(&line[end..]);
                    return Some(out);
                }
                count += matching.len();
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

fn replace_js_literal(line: &str, ordinal: usize, replacement: &str) -> Option<String> {
    let code = strip_js_line_comment(line);
    let literals = crate::kirikiri::scan_tjs_literals(code);
    let lit = literals.get(ordinal)?;
    let safe = crate::kirikiri::sanitize_expr_translation(replacement, lit.quote);
    let mut out = String::with_capacity(line.len() + safe.len());
    out.push_str(&line[..lit.content_start]);
    out.push_str(&safe);
    out.push_str(&line[lit.content_end..]);
    Some(out)
}
