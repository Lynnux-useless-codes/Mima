/// Byte offset of the first visible message character on a KAG line, after
/// leading tags and indentation.
pub(crate) fn message_start(line: &str) -> Option<usize> {
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next()?;
        if ch.is_whitespace() {
            pos += ch.len_utf8();
            continue;
        }
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                if is_inline_text_tag(&line[pos..end]) {
                    return Some(pos);
                }
                pos = end;
                continue;
            }
            return Some(pos);
        }
        return Some(pos);
    }
    None
}

fn parse_attr_string(tag: &str, key: &str) -> Option<String> {
    let attr = parse_tag_attrs(tag).into_iter().find(|a| a.name == key)?;
    Some(attr.value)
}

#[derive(Debug, Clone)]
pub(crate) struct TagAttr {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) value_start: usize,
    pub(crate) value_end: usize,
    pub(crate) quote: char,
    pub(crate) literal: bool,
}

/// Lightweight KAG tag attribute parser. `tag` includes the outer brackets.
pub(crate) fn parse_tag_attrs(tag: &str) -> Vec<TagAttr> {
    let mut out = Vec::new();
    if tag.len() < 2 || !tag.starts_with('[') || !tag.ends_with(']') {
        return out;
    }
    let inner = &tag[1..tag.len() - 1];
    let base = 1usize;
    let mut pos = 0usize;
    // Skip tag name.
    while pos < inner.len() {
        let ch = inner[pos..].chars().next().unwrap();
        if ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    while pos < inner.len() {
        // Skip whitespace
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() {
            break;
        }
        let name_start = pos;
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() || ch == '=' {
                break;
            }
            pos += ch.len_utf8();
        }
        let name = inner[name_start..pos].to_string();
        if name.is_empty() {
            pos += inner[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            continue;
        }
        // Skip whitespace before '='
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() || !inner[pos..].starts_with('=') {
            // Flag attribute without value.
            continue;
        }
        pos += 1;
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() {
            break;
        }
        let first = inner[pos..].chars().next().unwrap();
        if first == '"' || first == '\'' {
            let quote = first;
            let value_start = pos + 1;
            let mut scan = value_start;
            let mut escaped = false;
            let mut end = inner.len();
            while scan < inner.len() {
                let ch = inner[scan..].chars().next().unwrap();
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == quote {
                    end = scan;
                    scan += ch.len_utf8();
                    break;
                }
                scan += ch.len_utf8();
            }
            let raw = &inner[value_start..end.min(inner.len())];
            let value = unescape_kag(raw, quote);
            out.push(TagAttr {
                name,
                value,
                value_start: base + value_start,
                value_end: base + end.min(inner.len()),
                quote,
                literal: true,
            });
            pos = scan;
        } else {
            let value_start = pos;
            while pos < inner.len() {
                let ch = inner[pos..].chars().next().unwrap();
                if ch.is_whitespace() {
                    break;
                }
                pos += ch.len_utf8();
            }
            let raw = &inner[value_start..pos];
            out.push(TagAttr {
                name,
                value: raw.to_string(),
                value_start: base + value_start,
                value_end: base + pos,
                quote: '\0',
                literal: false,
            });
        }
    }
    out
}

fn unescape_kag(raw: &str, quote: char) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    let _ = quote;
    out
}

/// Replace `[ruby_c t="..." r="..."]` inline ruby tags with their base text.
/// Japanese phonetic readings are meaningless in a translated script; the
/// base text is still translated normally.
pub(crate) fn expand_ruby_c(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(text, pos) {
                let tag = &text[pos..end];
                let is_ruby = tag
                    .strip_prefix('[')
                    .map(|s| s.starts_with("ruby_c") && s[6..].chars().next().map(|c| c.is_whitespace() || c == ']').unwrap_or(true))
                    .unwrap_or(false);
                if is_ruby {
                    if let Some(base) = parse_attr_string(tag, "t") {
                        out.push_str(&base);
                    } else {
                        out.push_str(tag);
                    }
                } else {
                    out.push_str(tag);
                }
                pos = end;
                continue;
            }
        }
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

/// Repair KAG `[...]` tags in a translation so they match the source exactly.
/// Models sometimes translate tag-like tokens (`[ハート]` -> `[Heart]`), drop
/// them, or wrap prose in brackets; KiriKiri treats any `[...]` as a tag and
/// aborts if a macro is missing. Exact matched tags keep their place; unmatched
/// translated tags are rewritten to the missing source tags (or removed), and
/// remaining source tags are inserted before the next matched tag.
fn repair_unclosed_quote_tags(text: &str) -> String {
    // Models sometimes emit `[r"` / `[l'` when the closing quote lands after
    // a short line-break tag instead of after it (`[r]`). KiriKiri treats
    // the unclosed bracket as a broken tag and can abort the script.
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' && tag_end(text, pos).is_none() {
            let after = &text[pos + 1..];
            let name_len: usize = after
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .map(char::len_utf8)
                .sum();
            let name = &after[..name_len];
            let next = after[name_len..].chars().next();
            if (1..=2).contains(&name.chars().count())
                && matches!(next, Some('"') | Some('\''))
            {
                // Drop `[name`, leave the quote for the dialogue text.
                pos += 1 + name_len;
                continue;
            }
        }
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

pub fn repair_kag_tags(source: &str, translation: &str) -> (String, bool) {
    let cleaned_translation = repair_unclosed_quote_tags(translation);
    let translation = cleaned_translation.as_str();
    let src_tags: Vec<String> = scan_tags_with_spans(source)
        .into_iter()
        .map(|(_, _, text)| text)
        .collect();
    if src_tags.is_empty() {
        // KiriKiri treats any unescaped `[` as a tag. If the source has no
        // tags, stray brackets in a model answer (e.g. leaked JSON fragments)
        // would abort the script with "tag does not exist". Render them as
        // full-width brackets instead of passing them to the engine.
        if !translation.contains('[') && !translation.contains(']') {
            return (translation.to_string(), false);
        }
        let escaped = translation.replace('[', "［").replace(']', "］");
        return (escaped, true);
    }
    let tr_tags = scan_tags_with_spans(translation);
    if src_tags.len() == tr_tags.len()
        && src_tags
            .iter()
            .zip(tr_tags.iter())
            .all(|(a, b)| a == &b.2)
    {
        return (translation.to_string(), false);
    }
    let n = src_tags.len();
    let m = tr_tags.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if src_tags[i] == tr_tags[j].2 {
                1 + dp[i + 1][j + 1]
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if src_tags[i] == tr_tags[j].2 {
            matches.push((i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let mut out = String::with_capacity(translation.len() + src_tags.len() * 8);
    let mut t_cursor = 0usize;
    let mut t_idx = 0usize;
    let mut s_idx = 0usize;
    for (si, tj) in matches.iter().copied().chain(std::iter::once((n, m))) {
        let region_end = if tj < m {
            tr_tags[tj].0
        } else {
            translation.len()
        };
        let missing: Vec<&str> = src_tags[s_idx..si].iter().map(|s| s.as_str()).collect();
        let mut mi = 0usize;
        for (ek, (estart, eend, _)) in tr_tags.iter().enumerate().take(tj).skip(t_idx) {
            let _ = ek;
            out.push_str(&translation[t_cursor..*estart]);
            if mi < missing.len() {
                out.push_str(missing[mi]);
                mi += 1;
            }
            t_cursor = *eend;
        }
        out.push_str(&translation[t_cursor..region_end]);
        t_cursor = region_end;
        while mi < missing.len() {
            out.push_str(missing[mi]);
            mi += 1;
        }
        if tj < m {
            out.push_str(&src_tags[si]);
            t_cursor = tr_tags[tj].1;
            t_idx = tj + 1;
            s_idx = si + 1;
        }
    }
    let changed = out != translation;
    (out, changed)
}

fn scan_tags_with_spans(s: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < s.len() {
        let ch = s[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(s, pos) {
                out.push((pos, end, s[pos..end].to_string()));
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    out
}

