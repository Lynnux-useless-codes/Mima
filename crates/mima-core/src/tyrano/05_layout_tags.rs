// Tag-span helpers shared by TyranoScript layout-space repair. Tyrano treats
// `[...]` as command syntax; whitespace inside a tag is never visible layout,
// and inserting full-width spaces there makes the engine look up a bogus tag
// name.

fn tag_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(text, pos) {
                spans.push((pos, end));
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    spans
}

fn in_tag_byte(spans: &[(usize, usize)], pos: usize) -> bool {
    spans.iter().any(|&(s, e)| pos >= s && pos < e)
}

fn in_tag_interior(spans: &[(usize, usize)], pos: usize) -> bool {
    spans.iter().any(|&(s, e)| pos > s && pos < e)
}

/// True when `start..end` overlaps a tag span. A zero-length insertion is
/// allowed directly before/after a tag, but not inside one.
fn range_overlaps_tag(spans: &[(usize, usize)], start: usize, end: usize) -> bool {
    if start == end {
        return in_tag_interior(spans, start);
    }
    spans.iter().any(|&(s, e)| start < e && end > s)
}

fn normalized_tag_whitespace(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    let mut last_space = false;
    for ch in tag.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

/// Restore tags whose only damage is converted/collapsed whitespace (the old
/// layout repair could turn `[emb exp="..."]` into `[emb　exp="..."]`).
/// Other mismatches are left for `repair_kag_tags`.
fn repair_tag_spaces(source: &str, translation: &str) -> String {
    let src_tags: Vec<&str> = tag_spans(source)
        .into_iter()
        .map(|(s, e)| &source[s..e])
        .collect();
    let tr_spans = tag_spans(translation);
    if src_tags.len() != tr_spans.len() {
        return translation.to_string();
    }
    let mut out = String::with_capacity(translation.len());
    let mut last = 0usize;
    let mut changed = false;
    for ((start, end), src) in tr_spans.iter().zip(src_tags.iter()) {
        let tr = &translation[*start..*end];
        if tr != *src
            && normalized_tag_whitespace(tr) == normalized_tag_whitespace(src)
        {
            out.push_str(&translation[last..*start]);
            out.push_str(src);
            last = *end;
            changed = true;
        }
    }
    if !changed {
        return translation.to_string();
    }
    out.push_str(&translation[last..]);
    out
}

fn find_non_tag_token(
    text: &str,
    spans: &[(usize, usize)],
    token: &str,
    from: usize,
) -> Option<usize> {
    let mut search = from.min(text.len());
    while search <= text.len() {
        let rel = text[search..].find(token)?;
        let start = search + rel;
        let end = start + token.len();
        if !range_overlaps_tag(spans, start, end) {
            return Some(start);
        }
        let ch = text[start..].chars().next()?;
        search = start + ch.len_utf8();
    }
    None
}

fn find_anchor(
    text: &str,
    spans: &[(usize, usize)],
    token: &str,
    from: usize,
) -> Option<(usize, usize)> {
    let mut search = from.min(text.len());
    while search <= text.len() {
        let rel = text[search..].find(token)?;
        let start = search + rel;
        let end = start + token.len();
        if !in_tag_interior(spans, start) && !in_tag_interior(spans, end) {
            return Some((start, end));
        }
        let ch = text[start..].chars().next()?;
        search = start + ch.len_utf8();
    }
    None
}
