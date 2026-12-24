fn parse_item_meanings(
    item: &Value,
    ground_lower: &str,
) -> (Vec<SaveMeaning>, String) {
    let mut meanings = Vec::new();
    let unclear_reason = item
        .get("unclear_reason")
        .and_then(|v| v.as_str())
        .map(|s| clip_chars(&sanitize_text(s.trim()), 320))
        .unwrap_or_default();
    let raw_meanings = item
        .get("meanings")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for mv in raw_meanings {
        if meanings.len() >= 3 {
            break;
        }
        let label_raw = mv
            .get("label")
            .or_else(|| mv.get("meaning"))
            .or_else(|| mv.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if label_raw.is_empty() {
            continue;
        }
        let label = clip_chars(&sanitize_text(label_raw), 90);
        let confidence = normalize_confidence(
            mv.get("confidence")
                .and_then(|v| v.as_str())
                .unwrap_or("possible"),
        );
        let mut evidence = Vec::new();
        match mv.get("evidence") {
            Some(Value::Array(arr)) => {
                for ev in arr {
                    if let Some(s) = ev.as_str() {
                        let s = clip_chars(&sanitize_text(s.trim()), 180);
                        if !s.is_empty()
                            && evidence_is_grounded(&s, ground_lower)
                            && !evidence.contains(&s)
                        {
                            evidence.push(s);
                        }
                    }
                }
            }
            Some(Value::String(s)) => {
                let s = clip_chars(&sanitize_text(s.trim()), 180);
                if !s.is_empty() && evidence_is_grounded(&s, ground_lower) {
                    evidence.push(s);
                }
            }
            _ => {}
        }
        if evidence.is_empty() {
            continue;
        }
        let reasoning = clip_chars(
            &sanitize_text(
                mv.get("reasoning")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
            ),
            240,
        );
        meanings.push(SaveMeaning {
            label,
            confidence,
            evidence,
            reasoning,
        });
    }
    (meanings, unclear_reason)
}

fn parse_explain_response(
    content: &str,
    requested: &[String],
    ground_lower: &str,
) -> std::result::Result<BTreeMap<String, (Vec<SaveMeaning>, String)>, String> {
    let value = parse_json_object(content)
        .ok_or_else(|| "AI response was not valid JSON".to_string())?;
    let requested_set: HashSet<&str> = requested.iter().map(|s| s.as_str()).collect();
    let mut out: BTreeMap<String, (Vec<SaveMeaning>, String)> = BTreeMap::new();

    let mut consider = |key: &str, item: &Value| {
        let key = key.trim();
        if key.is_empty() || !requested_set.contains(key) {
            return;
        }
        let (meanings, unclear_reason) = parse_item_meanings(item, ground_lower);
        out.entry(key.to_string())
            .or_insert((meanings, unclear_reason));
    };

    if let Some(fields) = value.get("fields") {
        if let Some(arr) = fields.as_array() {
            for item in arr {
                let key = item.get("key").and_then(|v| v.as_str()).unwrap_or("");
                consider(key, item);
            }
        } else if let Some(obj) = fields.as_object() {
            for (k, item) in obj {
                if item.is_object() {
                    consider(k, item);
                }
            }
        }
    } else if let Some(obj) = value.as_object() {
        for (k, item) in obj {
            if requested_set.contains(k.as_str()) && item.is_object() {
                consider(k, item);
            }
        }
    }
    Ok(out)
}

/// Options for talking to the active AI provider.
pub struct ExplainOptions<'a> {
    pub ai: &'a crate::provider::ProviderConfig,
    /// Local analytics attribution (optional empty strings are allowed).
    pub project_id: &'a str,
    pub project_name: &'a str,
    pub project_path: &'a str,
}

/// One incrementally delivered batch of explanations.
#[derive(Clone)]
pub struct ExplainBatchOutcome {
    pub results: Vec<SaveFieldKnowledge>,
    pub done: usize,
    pub total: usize,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Explain fields in a save file with a local Ollama model.
///
/// `only_keys` limits which normalized field templates to explain; `None`
/// explains every template in the save. Results are delivered incrementally
/// through `on_batch`, and checking `cancel` stops between batches.
#[allow(clippy::too_many_arguments)]
pub fn explain_fields(
    opts: &ExplainOptions,
    save_path: &Path,
    folder_files: &[PathBuf],
    only_keys: Option<&[String]>,
    notes: &BTreeMap<String, String>,
    cancel: &std::sync::atomic::AtomicBool,
    on_batch: &mut dyn FnMut(ExplainBatchOutcome),
) -> std::result::Result<(), String> {
    use std::sync::atomic::Ordering;
    let loaded = load_save_path(save_path)
        .map_err(|e| format!("Could not read/parse {}: {e}", save_path.display()))?;
    let mut groups = collect_groups(&loaded);
    if let Some(only) = only_keys {
        let wanted: HashSet<&str> = only.iter().map(|s| s.as_str()).collect();
        let mut order: HashMap<&str, usize> = HashMap::new();
        for (i, k) in only.iter().enumerate() {
            order.entry(k.as_str()).or_insert(i);
        }
        groups.retain(|g| wanted.contains(g.key.as_str()));
        groups.sort_by_key(|g| order.get(g.key.as_str()).copied().unwrap_or(usize::MAX));
    }
    if groups.is_empty() {
        return Ok(());
    }
    let file_label = save_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| save_path.to_string_lossy().into_owned());
    let folder_label = save_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let related = build_related_index(save_path, folder_files);
    let batches = build_batches(&loaded, &groups, &related, notes, &file_label, &folder_label);
    let total = groups.len();
    let mut done = 0usize;
    for batch in batches {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let user = batch.user.clone();
        // Grounding is checked against the facts/notes sent in this request only.
        let ground_lower = user.to_lowercase();
        let reply = opts
            .ai
            .chat_text_reply(SYSTEM_PROMPT, &user, 0.2, 1600, false)
            .map_err(|e| e.to_string())?;
        let content = reply.text;
        let token_total = reply.tokens.input
            + reply.tokens.output
            + reply.tokens.reasoning
            + reply.tokens.cache_read
            + reply.tokens.cache_write;
        if token_total > 0 {
            crate::analytics::record_analytics_event(crate::analytics::AnalyticsEvent {
                operation: "save_explain".into(),
                tokens: reply.tokens,
                tokens_estimated: reply.estimated,
                project_id: opts.project_id.to_string(),
                project_name: opts.project_name.to_string(),
                project_path: opts.project_path.to_string(),
                provider: opts.ai.provider.id().to_string(),
                model: opts.ai.model.clone(),
                ..Default::default()
            });
        }
        let parsed = parse_explain_response(&content, &batch.keys, &ground_lower)?;
        if parsed.is_empty() {
            return Err(format!(
                "AI response did not include any requested field ({})",
                batch.keys.join(", ")
            ));
        }
        let now = now_secs();
        let mut results = Vec::new();
        for key in &batch.keys {
            if let Some((meanings, unclear_reason)) = parsed.get(key) {
                results.push(SaveFieldKnowledge {
                    key: key.clone(),
                    note: String::new(),
                    meanings: meanings.clone(),
                    unclear_reason: unclear_reason.clone(),
                    explained_at: Some(now),
                    model: opts.ai.model.clone(),
                    stale: false,
                });
            }
        }
        done += batch.keys.len();
        on_batch(ExplainBatchOutcome {
            results,
            done: done.min(total),
            total,
        });
        if cancel.load(Ordering::SeqCst) {
            break;
        }
    }
    Ok(())
}

/// Build the exact prompts that would be sent for a save (for debugging and
/// tests). Does not contact Ollama.
pub fn debug_prompts(save_path: &Path, folder_files: &[PathBuf]) -> Result<Vec<String>> {
    let loaded = load_save_path(save_path).map_err(anyhow::Error::msg)?;
    let groups = collect_groups(&loaded);
    let file_label = save_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder_label = save_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let related = build_related_index(save_path, folder_files);
    let batches = build_batches(
        &loaded,
        &groups,
        &related,
        &BTreeMap::new(),
        &file_label,
        &folder_label,
    );
    Ok(batches.into_iter().map(|b| b.user).collect())
}

