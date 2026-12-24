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

