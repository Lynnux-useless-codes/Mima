//! The guard: mechanical validation and repair of model answers.
//!
//! Ported (and hardened) from think_off_proxy.py — every rule in here
//! was learned the hard way:
//!   - keep-codes must match the source counts exactly
//!   - no control codes may be added or dropped (tokenizer capped at
//!     1-2 letters so `\acYou` splits into code + word)
//!   - leading/trailing whitespace must survive
//!   - `\ac`/`\ar` glued to English text gets a separating space
//!   - `%1` placeholders must survive

use std::collections::HashMap;

/// A translated string with validation verdict + optional repairs applied.
pub struct Guarded {
    pub text: String,
    pub problems: Vec<String>,
}

/// Tokenize control codes: `\FS[32]`, `\I[15]`, `\ac`, `\>`, `\.`, `\|`.
/// Letter codes are capped at 1-2 letters so a code glued to English
/// text (`\acYou`) still tokenizes as `\ac` + `You`.
/// Works on char boundaries (sources contain multi-byte Japanese).
pub fn code_tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(bs) = rest.find('\\') {
        let after_bs = &rest[bs + 1..];
        let all_letters: usize = after_bs.chars().take_while(|c| c.is_ascii_alphabetic()).count();
        let letters = all_letters.min(2);
        if (1..=2).contains(&letters) {
            let after_letters = &after_bs[letters..];
            if after_letters.starts_with('[') {
                if let Some(end) = after_letters.find(']') {
                    let token_end = bs + 1 + letters + end + 1;
                    out.push(&rest[bs..token_end]);
                    rest = &rest[token_end..];
                    continue;
                }
            }
            // bare letter code: \ac, \ar
            let token_end = bs + 1 + letters;
            out.push(&rest[bs..token_end]);
            rest = &rest[token_end..];
            continue;
        }
        // symbol code: \> \. \| \!
        if let Some(c) = after_bs.chars().next() {
            if !c.is_ascii_alphanumeric() {
                let token_end = bs + 1 + c.len_utf8();
                out.push(&rest[bs..token_end]);
                rest = &rest[token_end..];
                continue;
            }
        }
        // lone backslash, not a code
        rest = &rest[bs + 1..];
    }
    out
}

fn counts<'a>(tokens: &[&'a str]) -> HashMap<&'a str, usize> {
    let mut m = HashMap::new();
    for t in tokens {
        *m.entry(*t).or_insert(0) += 1;
    }
    m
}

/// Validate + repair a translation against its source.
pub fn enforce(source: &str, keep: &[String], translation: &str) -> Guarded {
    let mut text = translation.to_string();
    let mut problems = Vec::new();

    // KiriKiri/KAG: bracket tags are real commands (`[ハート]`, `[r]`,
    // `[pcms]`). Models sometimes translate or drop them, which crashes the
    // engine at runtime; restore the source tag sequence mechanically.
    if keep.iter().any(|k| k.starts_with('[') && k.ends_with(']')) {
        let (repaired, changed) = crate::kirikiri::repair_kag_tags(source, &text);
        if changed {
            text = repaired;
            problems.push("KAG tag mismatch -> repaired".into());
        }
    }

    // 1. keep-code counts must match the source exactly.
    for code in keep {
        let want = source.matches(code.as_str()).count();
        let have = text.matches(code.as_str()).count();
        if have < want {
            // Only repair with tokens that are pure ASCII control codes; a
            // token containing game text (e.g. a speaker name) must never be
            // re-inserted — that is what appended garbage names once.
            if !code.is_ascii() {
                problems.push(format!(
                    "{code} expected {want}, got {have} -> not appended (non-code token)"
                ));
                continue;
            }
            let pad = code.repeat(want - have);
            // append before trailing whitespace to preserve it
            let trimmed = text.trim_end();
            let tail = &text[trimmed.len()..];
            text = format!("{}{}{}", trimmed, pad, tail);
            problems.push(format!("{code} expected {want}, got {have} -> appended"));
        }
    }

    // 2. no codes added or dropped.
    let src_tokens = counts(&code_tokens(source));
    let tr_tokens = counts(&code_tokens(&text));
    if src_tokens != tr_tokens {
        let mut diffs: Vec<String> = Vec::new();
        for (tok, want) in &src_tokens {
            let have = tr_tokens.get(*tok).copied().unwrap_or(0);
            if have != *want {
                diffs.push(format!("{tok}: {want} -> {have}"));
            }
        }
        problems.push(format!("control-code mismatch: {}", diffs.join(", ")));
    }

    // 3. %N placeholders survive.
    for ph in placeholder_tokens(source) {
        let want = source.matches(ph.as_str()).count();
        let have = text.matches(ph.as_str()).count();
        if have != want {
            problems.push(format!("placeholder {ph}: {want} -> {have}"));
        }
    }

    // 4. leading/trailing whitespace survives.
    let lead_len = source.len() - source.trim_start().len();
    let tail_len = source.len() - source.trim_end().len();
    if lead_len > 0 && !text.starts_with(&source[..lead_len]) {
        problems.push("leading whitespace lost".into());
    }
    if tail_len > 0 && !text.ends_with(&source[source.len() - tail_len..]) {
        problems.push("trailing whitespace lost".into());
    }

    // 5. letter codes glued to English text get a separating space
    //    (the `\acYou` tokenizer quirk that ate three days once).
    for code in keep {
        if is_bare_letter_code(code) {
            let mut fixed = text.clone();
            let mut search_from = 0;
            while search_from < fixed.len() {
                let Some(pos) = fixed[search_from..].find(code.as_str()) else { break };
                let at = search_from + pos;
                let after = at + code.len();
                if fixed
                    .get(after..)
                    .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphabetic()))
                {
                    fixed.insert(after, ' ');
                    // `after` now points at the inserted ASCII space.
                    search_from = after + 1;
                } else {
                    // `after` is always a char boundary (end of an ASCII code);
                    // advancing by one byte could land inside a CJK character.
                    search_from = after;
                }
            }
            if fixed != text {
                problems.push(format!("{code} glued to text -> separated"));
                text = fixed;
            }
        }
    }

    Guarded { text, problems }
}

fn is_bare_letter_code(code: &str) -> bool {
    let b = code.as_bytes();
    b.len() >= 2
        && b[0] == b'\\'
        && b[1..].iter().all(|c| c.is_ascii_alphabetic())
        && b.len() <= 3
}

/// %1, %2 … placeholders (RPG Maker battle/system messages).
fn placeholder_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'%' && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            out.push(text[i..j].to_string());
            i = j;
        } else {
            i += 1;
        }
    }
    out.into_iter().fold(Vec::new(), |mut acc, ph| {
        if !acc.contains(&ph) {
            acc.push(ph);
        }
        acc
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_splits_glued_code() {
        assert_eq!(code_tokens(r"\acYou've"), vec![r"\ac"]);
        assert_eq!(code_tokens(r"\FS[32]hi"), vec![r"\FS[32]"]);
        assert_eq!(code_tokens(r"\> ok"), vec![r"\>"]);
    }

    #[test]
    fn keeps_counts_and_flags_appends() {
        let g = enforce(r"\ac源", &[r"\ac".into()], "plain, code missing");
        assert!(g.text.contains(r"\ac"));
        assert!(!g.problems.is_empty());
    }

    #[test]
    fn glued_code_gets_separated() {
        let g = enforce(
            r"\ac源テキスト",
            &[r"\ac".into()],
            r"\acTranslated text",
        );
        assert!(g.text.starts_with(r"\ac Translated"));
        assert!(g.problems.iter().any(|p| p.contains("separated")));
    }

    #[test]
    fn letter_code_before_multibyte_text_does_not_panic() {
        let g = enforce(r"\ac「源」", &[r"\ac".into()], r"\ac「訳」");
        assert_eq!(g.text, r"\ac「訳」");
        let g = enforce(r"あ\ac「源」", &[r"\ac".into()], r"あ\ac「訳」");
        assert_eq!(g.text, r"あ\ac「訳」");
    }

    #[test]
    fn name_between_color_codes_is_not_a_code_token() {
        let tokens = code_tokens(r"\C[18]洗脳済み戦闘員２１号\C[0]\FS[22]");
        assert_eq!(tokens, vec![r"\C[18]", r"\C[0]", r"\FS[22]"]);
    }

    #[test]
    fn repair_kag_tags_fixes_translated_and_dropped_tags() {
        let (out, changed) =
            crate::kirikiri::repair_kag_tags("「サイコー！[ハート]」[pcms]", "\"Best! [Heart]\"[pcms]");
        assert!(changed);
        assert_eq!(out, "\"Best! [ハート]\"[pcms]");
        let (out2, changed2) = crate::kirikiri::repair_kag_tags(
            "「あ[ハート]　い[r]う」[pcms]",
            "\"A! B! C!\"[pcms]",
        );
        assert!(changed2);
        assert_eq!(out2, "\"A! B! C!\"[ハート][r][pcms]");
    }

    #[test]
    fn clean_translation_is_quiet() {
        let g = enforce(
            r"\FS[32]源です",
            &[r"\FS[32]".into()],
            r"\FS[32]It's the source.",
        );
        assert!(g.problems.is_empty());
    }
}
