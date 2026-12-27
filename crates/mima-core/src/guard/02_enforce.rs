/// Validate + repair a translation against its source.
pub fn enforce(source: &str, keep: &[String], translation: &str) -> Guarded {
    let mut text = translation.to_string();
    let mut problems = Vec::new();

    if let Some(repaired) = repair_colon_markup(source, &text) {
        text = repaired;
        problems.push("colon markup mismatch -> repaired".into());
    }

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
