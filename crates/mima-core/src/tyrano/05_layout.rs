// TyranoScript UI strings use runs of full-width spaces (and repeated ASCII
// spaces) to align columns. Those runs are layout, not prose; keep them exact
// through translation and repair older translations that collapsed them.

fn is_layout_space(c: char) -> bool {
    c == ' ' || c == '\u{3000}' || c == '\t'
}

/// Internal whitespace runs that should stay byte-identical: full-width/tab
/// runs, or repeated ASCII spaces, excluding leading/trailing padding and
/// spaces inside `[...]` tags.
fn internal_layout_runs(text: &str) -> Vec<(usize, usize)> {
    let spans = tag_spans(text);
    let mut runs = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if !is_layout_space(ch) {
            continue;
        }
        let mut end = start + ch.len_utf8();
        let mut count = 1usize;
        let mut has_wide = ch == '\u{3000}' || ch == '\t';
        while let Some(&(next_i, next_ch)) = chars.peek() {
            if !is_layout_space(next_ch) {
                break;
            }
            chars.next();
            end = next_i + next_ch.len_utf8();
            count += 1;
            has_wide |= next_ch == '\u{3000}' || next_ch == '\t';
        }
        let leading_or_trailing =
            text[..start].trim().is_empty() || text[end..].trim().is_empty();
        if !range_overlaps_tag(&spans, start, end)
            && !leading_or_trailing
            && (has_wide || count >= 2)
        {
            runs.push((start, end));
        }
    }
    runs
}

/// Encode layout whitespace runs as visible keep markers for the model.
/// Returns the encoded text and `(marker, original_spaces)` pairs.
pub(crate) fn encode_layout_spaces(source: &str) -> (String, Vec<(String, String)>) {
    let runs = internal_layout_runs(source);
    if runs.is_empty() {
        return (source.to_string(), Vec::new());
    }
    let mut out = String::with_capacity(source.len() + runs.len() * 16);
    let mut mapping = Vec::with_capacity(runs.len());
    let mut last = 0usize;
    for (index, (start, end)) in runs.into_iter().enumerate() {
        out.push_str(&source[last..start]);
        let token = format!("⟦MIMA_WS_{index}⟧");
        out.push_str(&token);
        mapping.push((token, source[start..end].to_string()));
        last = end;
    }
    out.push_str(&source[last..]);
    (out, mapping)
}

fn apply_modifications(
    translation: &str,
    mut mods: Vec<(usize, usize, String)>,
) -> String {
    if mods.is_empty() {
        return translation.to_string();
    }
    mods.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = translation.to_string();
    let mut last_start = usize::MAX;
    for (start, end, replacement) in mods {
        if end > last_start && start < last_start {
            continue;
        }
        if start > end || end > out.len() {
            continue;
        }
        if !out.is_char_boundary(start) || !out.is_char_boundary(end) {
            continue;
        }
        out.replace_range(start..end, &replacement);
        last_start = start;
    }
    out
}

fn ws_before(text: &str, pos: usize, spans: &[(usize, usize)]) -> usize {
    let mut start = pos.min(text.len());
    while start > 0 {
        let Some((i, ch)) = text[..start].char_indices().next_back() else {
            break;
        };
        if in_tag_byte(spans, i) || !ch.is_whitespace() {
            break;
        }
        start = i;
    }
    start
}

fn ws_after(text: &str, pos: usize, spans: &[(usize, usize)]) -> usize {
    let mut end = pos.min(text.len());
    for (rel, ch) in text[end..].char_indices() {
        let at = end + rel;
        if in_tag_byte(spans, at) || !ch.is_whitespace() {
            break;
        }
        end = at + ch.len_utf8();
    }
    end
}

fn non_tag_whitespace_runs(
    text: &str,
    spans: &[(usize, usize)],
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if !ch.is_whitespace() || in_tag_byte(spans, start) {
            continue;
        }
        let mut end = start + ch.len_utf8();
        while let Some(&(next_i, next_ch)) = chars.peek() {
            if !next_ch.is_whitespace() || in_tag_byte(spans, next_i) {
                break;
            }
            chars.next();
            end = next_i + next_ch.len_utf8();
        }
        if !range_overlaps_tag(spans, start, end) {
            out.push((start, end));
        }
    }
    out
}

fn ascii_core(segment: &str) -> Option<&str> {
    let spans = tag_spans(segment);
    let bytes = segment.as_bytes();
    let mut best: Option<&str> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if !in_tag_byte(&spans, i) && bytes[i].is_ascii_graphic() {
            let start = i;
            while i < bytes.len()
                && !in_tag_byte(&spans, i)
                && bytes[i].is_ascii_graphic()
            {
                i += 1;
            }
            let token = &segment[start..i];
            if token.len() >= 2
                && token.chars().any(|c| c.is_ascii_alphanumeric())
                && best.map(|b| token.len() > b.len()).unwrap_or(true)
            {
                best = Some(token);
            }
        } else {
            i += 1;
        }
    }
    best
}

/// Restore TyranoScript layout whitespace in a translation that lost it.
/// Returns the translation unchanged when all source runs are already present
/// in order.
pub fn preserve_layout_spacing(source: &str, translation: &str) -> String {
    let repaired_tags = repair_tag_spaces(source, translation);
    let translation = repaired_tags.as_str();
    let runs = internal_layout_runs(source);
    if runs.is_empty() || source.is_empty() || translation.is_empty() {
        return translation.to_string();
    }
    let spans = tag_spans(translation);
    // Already exact (e.g. decoded from keep markers)?
    let mut search = 0usize;
    let mut all_present = true;
    for (start, end) in &runs {
        let run = &source[*start..*end];
        if let Some(at) = find_non_tag_token(translation, &spans, run, search) {
            search = at + run.len();
        } else {
            all_present = false;
            break;
        }
    }
    if all_present {
        return translation.to_string();
    }

    let mut segments: Vec<&str> = Vec::with_capacity(runs.len() + 1);
    let mut cursor = 0usize;
    for (start, end) in &runs {
        segments.push(&source[cursor..*start]);
        cursor = *end;
    }
    segments.push(&source[cursor..]);

    // Exact anchor for each source segment, found in source order.
    let mut exact: Vec<Option<(usize, usize)>> = vec![None; segments.len()];
    let mut anchor_search = 0usize;
    let mut anchor_spans: Vec<(usize, usize)> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        let token = segment.trim();
        if token.is_empty() {
            continue;
        }
        if let Some((start, end)) =
            find_anchor(translation, &spans, token, anchor_search)
        {
            exact[index] = Some((start, end));
            anchor_spans.push((start, end));
            anchor_search = end;
        }
    }

    let mut mods: Vec<(usize, usize, String)> = Vec::new();
    let mut handled = vec![false; runs.len()];
    let mut used_ranges: Vec<(usize, usize)> = Vec::new();

    for k in 0..runs.len() {
        let run = &source[runs[k].0..runs[k].1];
        let left = exact[k];
        let right = exact[k + 1];
        let gap = if let Some((rs, _)) = right {
            let start = ws_before(translation, rs, &spans);
            Some((start, rs))
        } else if let Some((_, le)) = left {
            let end = ws_after(translation, le, &spans);
            Some((le, end))
        } else {
            None
        };
        if let Some((start, end)) = gap {
            let overlaps = range_overlaps_tag(&spans, start, end)
                || used_ranges
                    .iter()
                    .any(|(s, e)| start < *e && end > *s || (start == *s && end == *e));
            if !overlaps {
                if &translation[start..end] != run {
                    mods.push((start, end, run.to_string()));
                }
                used_ranges.push((start, end));
                handled[k] = true;
            }
        }
    }

    // Runs without exact anchors: try ASCII/digit cores from adjacent segments
    // (e.g. `300円` -> `300`), then fall back to positional matching.
    for k in 0..runs.len() {
        if handled[k] {
            continue;
        }
        let run = &source[runs[k].0..runs[k].1];
        let left_core = if exact[k].is_none() {
            ascii_core(segments[k].trim()).and_then(|tok| {
                find_non_tag_token(translation, &spans, tok, 0)
                    .map(|s| (s, s + tok.len()))
            })
        } else {
            None
        };
        let right_core = if exact[k + 1].is_none() {
            ascii_core(segments[k + 1].trim()).and_then(|tok| {
                find_non_tag_token(translation, &spans, tok, 0)
                    .map(|s| (s, s + tok.len()))
            })
        } else {
            None
        };
        let gap = if let Some((rs, _)) = right_core.or(exact[k + 1]) {
            Some((ws_before(translation, rs, &spans), rs))
        } else if let Some((_, le)) = left_core.or(exact[k]) {
            Some((le, ws_after(translation, le, &spans)))
        } else {
            None
        };
        if let Some((start, end)) = gap {
            let overlaps = range_overlaps_tag(&spans, start, end)
                || used_ranges
                    .iter()
                    .any(|(s, e)| start < *e && end > *s)
                || anchor_spans
                    .iter()
                    .any(|(s, e)| start < *e && end > *s);
            if !overlaps {
                if &translation[start..end] != run {
                    mods.push((start, end, run.to_string()));
                }
                used_ranges.push((start, end));
                handled[k] = true;
            }
        }
    }

    // Remaining runs: choose the closest unused non-tag whitespace run by
    // relative position in the string.
    let mut ws_runs = non_tag_whitespace_runs(translation, &spans);
    ws_runs.retain(|(start, end)| {
        !anchor_spans
            .iter()
            .any(|(s, e)| start < e && end > s)
    });
    for k in 0..runs.len() {
        if handled[k] {
            continue;
        }
        let run = &source[runs[k].0..runs[k].1];
        let src_frac = runs[k].0 as f64 / source.len().max(1) as f64;
        let mut best: Option<(f64, usize, usize, usize)> = None;
        for (idx, (start, end)) in ws_runs.iter().enumerate() {
            let overlaps = used_ranges
                .iter()
                .any(|(s, e)| start < e && end > s || (start == s && end == e));
            if overlaps {
                continue;
            }
            let mid = (*start + *end) as f64 / 2.0 / translation.len().max(1) as f64;
            let distance = (mid - src_frac).abs();
            if best.map(|(d, _, _, _)| distance < d).unwrap_or(true) {
                best = Some((distance, idx, *start, *end));
            }
        }
        if let Some((_, idx, start, end)) = best {
            if &translation[start..end] != run {
                mods.push((start, end, run.to_string()));
            }
            used_ranges.push((start, end));
            ws_runs.remove(idx);
        }
    }

    apply_modifications(translation, mods)
}
