// Colon-delimited markup used by some RPG Maker plugins/events, e.g.
// `:::anomaly_text:::`, `:::end_anomaly:::`. Some source strings also have
// editor line wraps inside a colon run (`::\n:`), so a delimiter is a run of
// at least two colons that may span a newline, and tag names are ASCII
// identifiers wedged between two such runs.

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn colon_runs(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b':' {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        let mut colons = 0usize;
        loop {
            if j < bytes.len() && bytes[j] == b':' {
                colons += 1;
                j += 1;
                continue;
            }
            if j < bytes.len() && bytes[j].is_ascii_whitespace() {
                let mut k = j;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len()
                    && bytes[k] == b':'
                    && bytes[j..k].contains(&b'\n')
                {
                    j = k;
                    continue;
                }
            }
            break;
        }
        if colons >= 2 {
            out.push((start, j));
            i = j.max(start + 1);
        } else {
            i = start + 1;
        }
    }
    out
}

/// Byte spans of colon-delimited markup chunks (including tag names and
/// newlines inside a wrapped colon run).
fn colon_markup_chunks(
    text: &str,
    vocab: Option<&std::collections::HashSet<String>>,
) -> Vec<(usize, usize)> {
    let runs = colon_runs(text);
    if runs.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut spans = runs.clone();
    let name_allowed = |start: usize, end: usize| -> bool {
        vocab
            .map(|set| set.contains(&text[start..end]))
            .unwrap_or(true)
    };
    for &(_, end) in &runs {
        let mut name_end = end;
        while name_end < bytes.len() && is_name_byte(bytes[name_end]) {
            name_end += 1;
        }
        if name_end > end
            && name_end + 1 < bytes.len()
            && bytes[name_end] == b':'
            && bytes[name_end + 1] == b':'
            && name_allowed(end, name_end)
        {
            spans.push((end, name_end));
        }
    }
    for &(start, _) in &runs {
        let mut name_start = start;
        while name_start > 0 && is_name_byte(bytes[name_start - 1]) {
            name_start -= 1;
        }
        if name_start > 1
            && bytes[name_start - 1] == b':'
            && bytes[name_start - 2] == b':'
            && name_allowed(name_start, start)
        {
            spans.push((name_start, start));
        }
    }
    spans.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in spans {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

/// Replace colon-delimited markup with stable placeholders before sending a
/// string to the AI model, returning the mapping needed to restore it.
pub fn encode_colon_markup(source: &str) -> (String, Vec<(String, String)>) {
    let chunks = colon_markup_chunks(source, None);
    if chunks.is_empty() {
        return (source.to_string(), Vec::new());
    }
    let mut out = String::with_capacity(source.len() + chunks.len() * 16);
    let mut mapping = Vec::with_capacity(chunks.len());
    let mut last = 0usize;
    for (index, (start, end)) in chunks.into_iter().enumerate() {
        out.push_str(&source[last..start]);
        let token = format!("⟦MIMA_TAG_{index}⟧");
        out.push_str(&token);
        mapping.push((token, source[start..end].to_string()));
        last = end;
    }
    out.push_str(&source[last..]);
    (out, mapping)
}

/// Put original markup back where placeholders survived.
pub fn restore_colon_markup(
    translation: &str,
    mapping: &[(String, String)],
) -> String {
    let mut out = translation.to_string();
    for (token, original) in mapping {
        if out.contains(token) {
            out = out.replace(token, original);
        }
    }
    out
}

fn adapt_edge_whitespace(source_slot: &str, translated_slot: &str) -> String {
    if source_slot.trim().is_empty() && translated_slot.trim().is_empty() {
        return source_slot.to_string();
    }
    if translated_slot.is_empty() {
        return String::new();
    }
    let trimmed = translated_slot.trim();
    if trimmed.is_empty() {
        return source_slot.to_string();
    }
    let lead_len = source_slot.len() - source_slot.trim_start().len();
    let trail_start = source_slot.trim_end().len();
    let mut out = String::with_capacity(source_slot.len() + trimmed.len());
    out.push_str(&source_slot[..lead_len]);
    out.push_str(trimmed);
    out.push_str(&source_slot[trail_start..]);
    out
}

/// Repair a translation whose colon markup was mangled by the model. Source
/// markup chunks always win; translated prose between them is kept.
pub fn repair_colon_markup(source: &str, translation: &str) -> Option<String> {
    let src_chunks = colon_markup_chunks(source, None);
    if src_chunks.is_empty() {
        return None;
    }
    let mut vocab = std::collections::HashSet::new();
    for &(start, end) in &src_chunks {
        let bytes = source.as_bytes();
        let mut i = start;
        while i < end {
            if !is_name_byte(bytes[i]) {
                i += 1;
                continue;
            }
            let token_start = i;
            while i < end && is_name_byte(bytes[i]) {
                i += 1;
            }
            vocab.insert(source[token_start..i].to_string());
        }
    }
    let tr_chunks = colon_markup_chunks(translation, Some(&vocab));
    let same_chunks = src_chunks.len() == tr_chunks.len()
        && src_chunks
            .iter()
            .zip(tr_chunks.iter())
            .all(|(a, b)| source[a.0..a.1] == translation[b.0..b.1]);
    if same_chunks {
        return None;
    }

    if src_chunks.len() == tr_chunks.len() {
        let mut out = String::with_capacity(source.len().max(translation.len()));
        let mut src_last = 0usize;
        let mut tr_last = 0usize;
        for (a, b) in src_chunks.iter().zip(tr_chunks.iter()) {
            out.push_str(&adapt_edge_whitespace(
                &source[src_last..a.0],
                &translation[tr_last..b.0],
            ));
            out.push_str(&source[a.0..a.1]);
            src_last = a.1;
            tr_last = b.1;
        }
        out.push_str(&adapt_edge_whitespace(
            &source[src_last..],
            &translation[tr_last..],
        ));
        return (out != translation).then_some(out);
    }

    // Different tag counts: align chunks by exact text, drop bogus model
    // tags, and insert any source chunks the model lost.
    let src_strings: Vec<&str> = src_chunks
        .iter()
        .map(|&(s, e)| &source[s..e])
        .collect();
    let tr_strings: Vec<&str> = tr_chunks
        .iter()
        .map(|&(s, e)| &translation[s..e])
        .collect();
    let n = src_strings.len();
    let m = tr_strings.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if src_strings[i] == tr_strings[j] {
                1 + dp[i + 1][j + 1]
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut match_for_tr: Vec<Option<usize>> = vec![None; m];
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if src_strings[i] == tr_strings[j] {
            match_for_tr[j] = Some(i);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let mut out = String::with_capacity(translation.len() + source.len());
    let mut cursor = 0usize;
    let mut next_src = 0usize;
    for (tj, &(ts, te)) in tr_chunks.iter().enumerate() {
        out.push_str(&translation[cursor..ts]);
        cursor = te;
        if let Some(si) = match_for_tr[tj] {
            while next_src < si {
                out.push_str(src_strings[next_src]);
                next_src += 1;
            }
            out.push_str(src_strings[si]);
            next_src = si + 1;
        }
    }
    out.push_str(&translation[cursor..]);
    while next_src < n {
        out.push_str(src_strings[next_src]);
        next_src += 1;
    }
    (out != translation).then_some(out)
}

#[cfg(test)]
mod colon_markup_tests {
    use super::*;

    const SRC116: &str = ":::anomaly_text:::間::::end_anomaly::::::anomaly_description::\n:メールの本文中に不自然な間や改行が含まれている。:::";
    const TR119_SRC: &str = ":::start_anomaly:::\n:::anomaly_text:::取\nり::::end_anomaly::::::anomaly_description:::\nメールの本文中に不自然な間や改行が含まれている。:::";

    #[test]
    fn encodes_and_restores_colon_markup() {
        let (encoded, mapping) = encode_colon_markup(SRC116);
        assert!(!encoded.contains(":::"));
        assert!(encoded.contains("⟦MIMA_TAG_0⟧"));
        assert_eq!(mapping.len(), 3);
        let translated = encoded.replacen("間", "Pause", 1).replace(
            "メールの本文中に不自然な間や改行が含まれている。",
            "There are unnatural pauses and line breaks within the body of the email.",
        );
        assert_eq!(
            restore_colon_markup(&translated, &mapping),
            ":::anomaly_text:::Pause::::end_anomaly::::::anomaly_description::\n:There are unnatural pauses and line breaks within the body of the email.:::"
        );
    }

    #[test]
    fn repair_fixes_mangled_chunks_and_restores_wrapped_newline() {
        let tr = ":::start_anomaly:::\n:::anomaly_text:::Take\nout::::end_anomaly::::::anomaly_description:::\n:There are unnatural pauses and line breaks within the body of the email.:::";
        let fixed = repair_colon_markup(TR119_SRC, tr).unwrap();
        assert!(fixed.starts_with(":::start_anomaly:::\n:::anomaly_text:::Take\nout"));
        assert!(fixed.contains("::::end_anomaly::::::anomaly_description:::\nThere are"));
        assert!(!fixed.contains("\n:There"));
    }

    #[test]
    fn repair_drops_extra_model_tag_and_keeps_prose() {
        let src = "れ::::end_anomaly::::::anomaly_description::\n:::start_anomaly::::::anomaly_text:::";
        let tr = ":::anomaly_text:::out::::end_anomaly::::::anomaly_description::\n:::start_anomaly::::::anomaly_text:::";
        let fixed = repair_colon_markup(src, tr).unwrap();
        assert_eq!(fixed, format!("out{}", &src["れ".len()..]));
        assert_eq!(repair_colon_markup(src, &fixed), None);
    }

    #[test]
    fn repair_ignores_english_words_after_closing_colons() {
        let src = ":::anomaly:::\n:::start_anomaly:::\n:::anomaly_text:::住所：東京都〇〇区〇〇1-2-3";
        let tr = ":::anomaly:::\n:::start_anomaly:::\n:::anomaly_text:::Address: 1-2-3, XX, XX-ku, Tokyo";
        assert_eq!(repair_colon_markup(src, tr), None);
    }
}
