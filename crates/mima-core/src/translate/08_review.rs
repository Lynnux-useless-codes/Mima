use std::collections::HashMap;

const SHE_WORDS: &[&str] = &["she", "her", "hers", "herself"];
const HE_WORDS: &[&str] = &["he", "him", "his", "himself"];
const I_WORDS: &[&str] = &["i", "me", "my", "mine", "myself"];
const YOU_WORDS: &[&str] = &["you", "your", "yours", "yourself"];

fn has_any_word(text: &str, words: &[&str]) -> bool {
    text.split(|c: char| !c.is_alphabetic() && c != '\'')
        .any(|token| words.iter().any(|word| token.eq_ignore_ascii_case(word)))
}

fn gender_pronoun(entry: &crate::glossary::GlossaryEntry) -> Option<bool> {
    // true = female, false = male, None = unknown/neutral
    let raw = entry.gender.as_deref()?.to_lowercase();
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if ["female", "woman", "girl", "she", "her", "f", "女", "女性"]
        .iter()
        .any(|needle| raw == *needle || raw.contains(needle))
    {
        return Some(true);
    }
    if ["male", "man", "boy", "he", "his", "him", "m", "男", "男性"]
        .iter()
        .any(|needle| raw == *needle || raw.contains(needle))
    {
        return Some(false);
    }
    None
}

/// Lightweight deterministic QA hint for a translated line. It returns a
/// problem string suitable for `GameString.problems` when the translation
/// contradicts an explicit Japanese pronoun or a glossary character's gender.
pub fn pronoun_suspect(
    source: &str,
    translation: &str,
    _speaker: Option<&str>,
    glossary: &[crate::glossary::GlossaryEntry],
) -> Option<String> {
    let tr = translation.trim();
    if tr.is_empty() {
        return None;
    }
    let tr_has_she = has_any_word(tr, SHE_WORDS);
    let tr_has_he = has_any_word(tr, HE_WORDS);
    let tr_has_i = has_any_word(tr, I_WORDS);
    let tr_has_you = has_any_word(tr, YOU_WORDS);

    let source_has_she = source.contains("彼女");
    let source_without_she = source.replace("彼女", "");
    let source_has_he = source_without_she.contains("彼");
    if source_has_she && tr_has_he && !tr_has_she {
        return Some(
            "possible pronoun drift: source has 彼女 (she) but translation uses he/him".into(),
        );
    }
    if source_has_he && tr_has_she && !tr_has_he {
        return Some(
            "possible pronoun drift: source has 彼 (he) but translation uses she/her".into(),
        );
    }

    let source_has_i = ["私", "僕", "俺", "わたし", "わたくし", "あたし", "自分"]
        .iter()
        .any(|p| source.contains(p));
    let source_has_you = ["あなた", "君", "お前"]
        .iter()
        .any(|p| source.contains(p));
    if source_has_you && tr_has_i && !tr_has_you {
        return Some(
            "possible person drift: second-person source (あなた/君) translated as I/me".into(),
        );
    }
    if source_has_i && tr_has_you && !tr_has_i {
        return Some(
            "possible person drift: first-person source (私/僕/俺) translated as you".into(),
        );
    }

    // Named characters with known glossary gender: flag only when the source
    // mentions exclusively one gender and the translation uses only the other.
    let mut mentioned_female = false;
    let mut mentioned_male = false;
    for entry in glossary {
        let term = entry.source.trim();
        if term.is_empty() || !source.contains(term) {
            continue;
        }
        match gender_pronoun(entry) {
            Some(true) => mentioned_female = true,
            Some(false) => mentioned_male = true,
            None => {}
        }
    }
    if mentioned_female && !mentioned_male && tr_has_he && !tr_has_she {
        return Some(
            "possible gender drift: glossary character is female but translation uses he/him"
                .into(),
        );
    }
    if mentioned_male && !mentioned_female && tr_has_she && !tr_has_he {
        return Some(
            "possible gender drift: glossary character is male but translation uses she/her"
                .into(),
        );
    }
    None
}

pub fn pronoun_suspect_indices(
    table: &crate::model::StringTable,
    glossary: &[crate::glossary::GlossaryEntry],
) -> Vec<usize> {
    table
        .strings
        .iter()
        .enumerate()
        .filter_map(|(idx, string)| {
            let translation = string.translation.as_deref()?.trim();
            if translation.is_empty() {
                return None;
            }
            pronoun_suspect(&string.source, translation, string.speaker.as_deref(), glossary)
                .map(|_| idx)
        })
        .collect()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PronounReviewItem {
    pub id: String,
    pub source: String,
    pub translation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

pub struct PronounReviewOptions<'a> {
    pub ai: &'a crate::provider::ProviderConfig,
    pub source_lang: &'a str,
    pub target_lang: &'a str,
    pub instruction: &'a str,
    pub glossary: &'a [crate::glossary::GlossaryEntry],
    pub project_id: &'a str,
    pub project_name: &'a str,
    pub project_path: &'a str,
}

/// Build review items for selected translated string indices, using the same
/// speaker/neighbor context as the translation pass and deterministic suspect
/// hints where available.
pub fn pronoun_review_items_for_indices(
    table: &crate::model::StringTable,
    indices: &[usize],
    glossary: &[crate::glossary::GlossaryEntry],
) -> Vec<PronounReviewItem> {
    let mut items = Vec::new();
    for &index in indices {
        let Some(string) = table.strings.get(index) else {
            continue;
        };
        let Some(translation) = string
            .translation
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        let mut context = translate_items_for_indices(table, &[index]);
        let Some(ctx) = context.pop() else {
            continue;
        };
        items.push(PronounReviewItem {
            id: index.to_string(),
            source: string.source.clone(),
            translation: translation.to_string(),
            speaker: ctx.speaker,
            before: ctx.before,
            after: ctx.after,
            keep: string.keep.clone(),
            issue: pronoun_suspect(
                &string.source,
                translation,
                string.speaker.as_deref(),
                glossary,
            ),
        });
    }
    items
}

fn review_system_prompt(opts: &PronounReviewOptions, items: &[PronounReviewItem]) -> String {
    let mut relevant: Vec<&crate::glossary::GlossaryEntry> = Vec::new();
    for entry in opts.glossary {
        if entry.source.trim().is_empty() || entry.target.trim().is_empty() {
            continue;
        }
        if entry.has_metadata()
            || items.iter().any(|item| {
                item.source.contains(entry.source.as_str())
                    || item.translation.contains(entry.source.as_str())
                    || item.before.iter().any(|l| l.contains(entry.source.as_str()))
                    || item.after.iter().any(|l| l.contains(entry.source.as_str()))
            })
        {
            relevant.push(entry);
        }
    }
    let glossary = glossary_block_from(&relevant);
    let extra = if opts.instruction.trim().is_empty() {
        String::new()
    } else {
        format!("Additional instruction: {}\n", opts.instruction.trim())
    };
    format!(
        "You are a localization QA editor reviewing existing translations from {source} to {target}. \
Fix ONLY speaker/addressee swaps, pronoun gender mistakes, and narrative perspective errors. \
Do not freely rewrite prose: preserve meaning, tone, markup, placeholders, line breaks and wording when no pronoun/perspective fix is needed. \
If a translation is already correct, return it unchanged exactly.\n\
Fields: source is Japanese/source text; translation is the current translation; speaker is who says the line; before/after are surrounding source lines; issue is a machine-detected hint (verify it, do not blindly trust it). Only translate/correct the translation field.\n\
\n{core}\n{glossary}\n{extra}\
Answer with JSON only: {{\"t\": {{\"<id>\": \"<corrected translation>\", ...}}}} with every id from the input.\n",
        source = opts.source_lang,
        target = opts.target_lang,
        core = CORE_PRONOUN_RULES,
        glossary = glossary,
        extra = extra,
    )
}

fn record_review_tokens(
    opts: &PronounReviewOptions,
    strings: u64,
    tokens: &crate::provider::UsageTokens,
    estimated: bool,
) {
    crate::analytics::record_analytics_event(crate::analytics::AnalyticsEvent {
        operation: "pronoun_review".into(),
        strings,
        tokens: tokens.clone(),
        tokens_estimated: estimated,
        project_id: opts.project_id.to_string(),
        project_name: opts.project_name.to_string(),
        project_path: opts.project_path.to_string(),
        provider: opts.ai.provider.id().to_string(),
        model: opts.ai.model.clone(),
        ..Default::default()
    });
}

fn request_review_chunk(
    opts: &PronounReviewOptions,
    items: &[PronounReviewItem],
    tokens: &mut crate::provider::UsageTokens,
    estimated: &mut bool,
) -> anyhow::Result<HashMap<String, String>> {
    let system = review_system_prompt(opts, items);
    let body = serde_json::to_string(items)?;
    let reply = opts.ai.chat_text_reply(&system, &body, 0.15, 4000, false)?;
    tokens.add(&reply.tokens);
    if reply.estimated {
        *estimated = true;
    }
    record_review_tokens(opts, items.len() as u64, &reply.tokens, reply.estimated);
    let answers = parse_answer(&reply.text)?;
    let mut results = HashMap::new();
    for item in items {
        if let Some(raw) = answers.get(&item.id) {
            if raw.trim().is_empty() {
                continue;
            }
            let guarded = guard::enforce(&item.source, &item.keep, raw);
            results.insert(item.id.clone(), guarded.text);
        }
    }
    Ok(results)
}

fn review_chunk_recursive(
    opts: &PronounReviewOptions,
    items: &[PronounReviewItem],
    tokens: &mut crate::provider::UsageTokens,
    estimated: &mut bool,
    control: &TranslateControl,
) -> anyhow::Result<HashMap<String, String>> {
    if items.is_empty() || control.is_cancelled() {
        return Ok(HashMap::new());
    }
    match request_review_chunk(opts, items, tokens, estimated) {
        Ok(map) => Ok(map),
        Err(err) if items.len() > 1 => {
            let text = err.to_string();
            if is_rate_limit_message(&text) || text.contains("not reachable") {
                return Err(err);
            }
            let mid = items.len() / 2;
            let mut left = review_chunk_recursive(opts, &items[..mid], tokens, estimated, control)?;
            let right = review_chunk_recursive(opts, &items[mid..], tokens, estimated, control)?;
            left.extend(right);
            Ok(left)
        }
        Err(err) => Err(err),
    }
}

/// Run an optional context-aware pronoun/perspective review pass over `items`.
/// Returns corrected translations keyed by item id (items that were already
/// correct may be returned unchanged).
pub fn review_pronoun_items(
    opts: &PronounReviewOptions,
    items: &[PronounReviewItem],
    batch_size: usize,
    control: &TranslateControl,
) -> anyhow::Result<HashMap<String, String>> {
    let batch_size = batch_size.max(1);
    let mut tokens = crate::provider::UsageTokens::default();
    let mut estimated = false;
    let mut out = HashMap::new();
    for chunk in items.chunks(batch_size) {
        if control.is_cancelled() {
            break;
        }
        let part = review_chunk_recursive(opts, chunk, &mut tokens, &mut estimated, control)?;
        out.extend(part);
    }
    Ok(out)
}
