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

/// RPG Maker plugin tags in display text: `<NEW:ドナ:メクール>`,
/// `<習得可:ドナ>`, `<♥>`, `<TE:10>`, etc. Avoids comparisons such as
/// `v[1] < 12` and `<=>`.
fn rpgm_tag_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel) = text[i + 1..].find('>') {
                let end = i + 1 + rel;
                let inner = &text[i + 1..end];
                if !inner.is_empty()
                    && !inner.contains('<')
                    && !inner.contains('\n')
                    && !inner.starts_with('=')
                    && !inner.starts_with(' ')
                    && !inner.starts_with('\t')
                {
                    out.push((i, end + 1));
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn rpgm_tags(text: &str) -> Vec<&str> {
    rpgm_tag_spans(text)
        .into_iter()
        .map(|(start, end)| &text[start..end])
        .collect()
}

fn strip_rpgm_tags(text: &str) -> String {
    let spans = rpgm_tag_spans(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for (start, end) in spans {
        out.push_str(&text[at..start]);
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// Split an MPP_ChoiceEX choice into its display label and trailing
/// `if(...)` / `en(...)` visibility condition. Returns `(label_without_space,
/// condition)`; the source has a space between them.
pub fn split_choice_condition(source: &str) -> Option<(&str, &str)> {
    let mut best: Option<usize> = None;
    for needle in [" if(", " en("] {
        let mut from = 0usize;
        while let Some(rel) = source[from..].find(needle) {
            let at = from + rel;
            let cond = &source[at + 1..];
            if cond.ends_with(')') {
                // Quick balance check so label text like "if(...)" inside a
                // sentence does not steal the whole string.
                let mut depth = 0i32;
                let mut quote: Option<char> = None;
                let mut balanced = true;
                for ch in cond.chars() {
                    if let Some(q) = quote {
                        if ch == q {
                            quote = None;
                        }
                        continue;
                    }
                    match ch {
                        '\'' | '"' => quote = Some(ch),
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth < 0 {
                                balanced = false;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if balanced && depth == 0 {
                    best = Some(match best {
                        Some(prev) => prev.max(at),
                        None => at,
                    });
                }
            }
            from = at + needle.len();
        }
    }
    let at = best?;
    Some((&source[..at], &source[at + 1..]))
}

fn is_choice_key(key: &str) -> bool {
    if key.is_empty() || key.starts_with("js/") {
        return false;
    }
    let Some((_, tail)) = key.rsplit_once("/c") else {
        return false;
    };
    !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit())
}

/// Keep tokens for an extracted RPG Maker string. Besides backslash control
/// codes and `${...}` template expressions, this protects plugin angle tags
/// and MPP_ChoiceEX `if(...)`/`en(...)` conditions from being translated.
pub fn rpgm_keep_tokens(key: &str, source: &str) -> Vec<String> {
    let mut out: Vec<String> = code_tokens(source)
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut push = |token: String| {
        if !out.contains(&token) {
            out.push(token);
        }
    };
    for expr in crate::jsstr::template_expressions(source) {
        push(expr);
    }
    if !key.starts_with("js/") {
        let (label, cond) = match split_choice_condition(source) {
            Some((label, cond)) => (label, Some(cond)),
            None => (source, None),
        };
        for tag in rpgm_tags(label) {
            push(tag.to_string());
        }
        if is_choice_key(key) {
            if let Some(cond) = cond {
                push(cond.to_string());
            }
        }
    }
    out
}

/// True when a trailing parenthesized piece looks like a translated or
/// malformed copy of an MPP_ChoiceEX condition.
fn looks_like_condition_tail(tail: &str) -> bool {
    tail.contains("v[")
        || tail.contains("v [")
        || tail.contains("s[")
        || tail.contains("s [")
        || tail.contains("$game")
        || tail.contains("en[")
        || tail.contains("en (")
        || tail.contains("if(")
        || tail.contains("if (")
        || tail.contains("===")
        || tail.contains(">=")
        || tail.contains("<=")
        || tail.contains("&&")
        || tail.contains("||")
}

fn repair_rpgm_markup(
    source: &str,
    translation: &str,
    src_tags: &[&str],
    has_condition: bool,
) -> String {
    let (_, cond, source_cond) = match split_choice_condition(source) {
        Some((label, cond)) => (label, Some(cond), true),
        None => (source, None, false),
    };
    let after_tags = strip_rpgm_tags(translation);
    let mut base = after_tags.trim_end().to_string();

    if has_condition && source_cond {
        let cond = cond.unwrap_or("");
        if !cond.is_empty() && base.ends_with(cond) {
            base.truncate(base.len() - cond.len());
            base = base.trim_end().to_string();
        } else if base.ends_with(')') {
            // Strip a translated/mangled condition such as `(v[17] >= 1)`
            // or `(en[v[20]>=2)` while leaving normal label parentheses.
            if let Some(open) = base.rfind('(') {
                let tail = &base[open..];
                if looks_like_condition_tail(tail) {
                    base.truncate(open);
                    base = base.trim_end().to_string();
                }
            }
        }
    }

    for tag in src_tags {
        base.push_str(tag);
    }
    if has_condition && source_cond {
        if let Some(cond) = cond {
            if !base.ends_with(' ') {
                base.push(' ');
            }
            base.push_str(cond);
        }
    }
    base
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

    // RPG Maker plugin markup: `<...>` tags and MPP_ChoiceEX trailing
    // `if(...)` / `en(...)` conditions are gameplay/code syntax. Models often
    // translate actor names inside `<NEW:...>` or drop the whole condition;
    // rebuild them mechanically from the source.
    let (source_label, source_cond) = match split_choice_condition(source) {
        Some((label, cond)) => (label, Some(cond)),
        None => (source, None),
    };
    let has_condition_keep = source_cond
        .map(|cond| keep.iter().any(|k| k == cond))
        .unwrap_or(false);
    let src_tags: Vec<&str> = rpgm_tags(source_label)
        .into_iter()
        .filter(|tag| keep.iter().any(|k| k == tag))
        .collect();
    if has_condition_keep || !src_tags.is_empty() {
        let tr_tags = rpgm_tags(&text);
        let condition_ok = !has_condition_keep
            || source_cond
                .map(|cond| text.trim_end().ends_with(cond))
                .unwrap_or(true);
        if tr_tags != src_tags || !condition_ok {
            let repaired = repair_rpgm_markup(source, &text, &src_tags, has_condition_keep);
            if repaired != text {
                text = repaired;
                problems.push("plugin tag/condition mismatch -> repaired".into());
            }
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
    fn template_expression_tokens_survive_guard() {
        let g = enforce(
            "習得した${this._tab.name}スキルはありません",
            &["${this._tab.name}".into()],
            "No learned ${this._tab.name} skills",
        );
        assert_eq!(g.text, "No learned ${this._tab.name} skills");
        assert!(g.problems.is_empty(), "{:?}", g.problems);
    }

    #[test]
    fn choice_plugin_tags_and_condition_are_restored() {
        let key = "Map052.json#e3/p3/c88";
        let source = "技を教えてもらう<習得可:ドナ>";
        let keep = rpgm_keep_tokens(key, source);
        assert!(keep.iter().any(|k| k == "<習得可:ドナ>"));
        let g = enforce(source, &keep, "Learn a Move <Acquirable:Dona>");
        assert_eq!(g.text, "Learn a Move<習得可:ドナ>");
        assert!(g.problems.iter().any(|p| p.contains("repaired")));

        let source = "ナデーロ<NEW:ドナ:ナデーロ> if(s[451])";
        let keep = rpgm_keep_tokens("Map052.json#e5/p1/c11", source);
        assert!(keep.iter().any(|k| k == "if(s[451])"));
        let g = enforce(source, &keep, "Nadero");
        assert_eq!(g.text, "Nadero<NEW:ドナ:ナデーロ> if(s[451])");

        let g = enforce(
            source,
            &keep,
            "Nadero<NEW:Dona:Nadero> if(s[451])",
        );
        assert_eq!(g.text, "Nadero<NEW:ドナ:ナデーロ> if(s[451])");
    }

    #[test]
    fn choice_condition_mangled_parenthesis_is_repaired_without_losing_label() {
        let source = "ミエナナール中（トイレに行きたい） en(v[20]>=2)";
        let keep = rpgm_keep_tokens("Map021.json#e10/p0/c323", source);
        let g = enforce(
            source,
            &keep,
            "During Mienanaru (I want to use the toilet) (en[v[20]>=2)",
        );
        assert_eq!(
            g.text,
            "During Mienanaru (I want to use the toilet) en(v[20]>=2)"
        );
        let g = enforce(source, &keep, "During Mienanaru (v[20] >= 2)");
        assert_eq!(g.text, "During Mienanaru en(v[20]>=2)");
    }

    #[test]
    fn valid_choice_markup_stays_unchanged() {
        let source = "エッチ<♥> en(v[16]>=1)";
        let keep = rpgm_keep_tokens("Map021.json#e6/p0/c427", source);
        let g = enforce(source, &keep, "Get it on<♥> en(v[16]>=1)");
        assert_eq!(g.text, "Get it on<♥> en(v[16]>=1)");
        assert!(g.problems.is_empty(), "{:?}", g.problems);
    }

    #[test]
    fn plugin_source_does_not_treat_angle_text_as_tag() {
        let keep = rpgm_keep_tokens(
            "js/plugins/particle/TRP_ParticleMZ_Editor.js#126945",
            "長押しクリックで複数<=>単体選択切り替え",
        );
        assert!(keep.is_empty(), "{keep:?}");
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
