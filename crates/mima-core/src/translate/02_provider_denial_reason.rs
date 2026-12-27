fn provider_denial_reason(err: &anyhow::Error) -> Option<String> {
    if let Some(denied) = err.downcast_ref::<ProviderContentDenial>() {
        if is_rate_limit_message(&denied.reason) {
            return None;
        }
        return Some(denied.reason.clone());
    }
    let message = err.to_string();
    if is_rate_limit_message(&message) {
        return None;
    }
    let lower = message.to_ascii_lowercase();
    if lower.contains("authentication")
        || lower.contains("not reachable")
        || lower.contains("not installed")
        || lower.contains("not found")
        || lower.contains("unsupported model")
    {
        return None;
    }
    if is_content_denial_message(&message) {
        Some(short_preview(&message, 240))
    } else {
        None
    }
}

fn short_preview(text: &str, max_chars: usize) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let trimmed = one_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn system_for_chunk(opts: &TranslateOptions, chunk: &[TranslateItem]) -> String {
    let mut relevant: Vec<&crate::glossary::GlossaryEntry> = Vec::new();
    for entry in opts.glossary {
        if entry.source.trim().is_empty() || entry.target.trim().is_empty() {
            continue;
        }
        if entry.has_metadata()
            || chunk
                .iter()
                .any(|i| i.text.contains(entry.source.as_str()))
        {
            relevant.push(entry);
        }
    }
    let glossary = glossary_block_from(&relevant);
    system_prompt(opts, &glossary)
}

fn record_translate_analytics(
    opts: &TranslateOptions,
    strings: u64,
    tokens: &crate::provider::UsageTokens,
    estimated: bool,
) {
    let token_total = tokens.input
        + tokens.output
        + tokens.reasoning
        + tokens.cache_read
        + tokens.cache_write;
    if strings > 0 || token_total > 0 {
        crate::analytics::record_analytics_event(crate::analytics::AnalyticsEvent {
            operation: opts.operation.to_string(),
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
}

/// Send one request for `chunk`, accumulating token usage. Returns a
/// `ProviderContentDenial` when the provider/model refuses the request.
fn request_chunk(
    opts: &TranslateOptions,
    system: &str,
    chunk: &[TranslateItem],
    attempt: usize,
    tokens: &mut crate::provider::UsageTokens,
    estimated: &mut bool,
) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let mut request_items: Vec<TranslateItem> = chunk.to_vec();
    if matches!(opts.engine, crate::adapter::EngineId::TyranoScript) {
        for item in &mut request_items {
            let (encoded, runs) = crate::tyrano::encode_layout_spaces(&item.text);
            if !runs.is_empty() {
                item.text = encoded;
                for (token, _) in runs {
                    item.keep.push(token);
                }
            }
        }
    }
    let colon_maps = encode_request_markup(&mut request_items);
    let system = with_markup_note(system, &colon_maps);
    let items_json = serde_json::to_string(&request_items)?;
    let reply = match opts
        .ai
        .chat_text_reply(&system, &items_json, 0.3, 4000, opts.think)
    {
        Ok(reply) => reply,
        Err(e) => {
            let message = e.to_string();
            if is_rate_limit_message(&message) || is_provider_unreachable(&e) {
                return Err(e);
            }
            if is_content_denial_message(&message) {
                return Err(anyhow::Error::new(ProviderContentDenial {
                    reason: short_preview(&message, 240),
                }));
            }
            return Err(e);
        }
    };
    tokens.add(&reply.tokens);
    if reply.estimated
        && (reply.tokens.input > 0
            || reply.tokens.output > 0
            || reply.tokens.reasoning > 0)
    {
        *estimated = true;
    }
    let content = reply.text;
    match parse_answer(&content) {
        Ok(mut translations) => {
            restore_response_markup(chunk, &mut translations, &colon_maps);
            if matches!(opts.engine, crate::adapter::EngineId::TyranoScript) {
                for item in chunk {
                    if let Some(tr) = translations.get_mut(&item.id) {
                        let (_, runs) = crate::tyrano::encode_layout_spaces(&item.text);
                        if !runs.is_empty() {
                            let mut decoded = tr.clone();
                            for (token, spaces) in &runs {
                                decoded = decoded.replace(token, spaces);
                            }
                            *tr = crate::tyrano::preserve_layout_spacing(&item.text, &decoded);
                        }
                    }
                }
            }
            Ok(translations)
        }
        Err(e) => {
            if looks_like_refusal(&content) {
                return Err(anyhow::Error::new(ProviderContentDenial {
                    reason: short_preview(&content, 240),
                }));
            }
            let path = std::env::temp_dir().join("mima-last-answer.txt");
            let _ = std::fs::write(&path, &content);
            let preview: String = content.chars().take(300).collect();
            eprintln!(
                "[mima] unparseable answer on attempt {attempt} ({} chars, saved to {}): {}",
                content.len(),
                path.display(),
                preview.replace('\n', "\\n")
            );
            Err(e)
        }
    }
}

fn apply_translations_to_chunk(
    opts: &TranslateOptions,
    chunk: &[TranslateItem],
    translations: &std::collections::HashMap<String, String>,
) -> Vec<TranslationResult> {
    let mut results = Vec::new();
    for item in chunk.iter() {
        if let Some(tr) = translations.get(&item.id) {
            if tr.trim().is_empty() {
                continue;
            }
            let mut guarded = guard::enforce(&item.text, &item.keep, tr);
            if matches!(
                opts.engine,
                crate::adapter::EngineId::Kirikiri | crate::adapter::EngineId::TyranoScript
            ) {
                let (repaired, changed) =
                    crate::kirikiri::repair_kag_tags(&item.text, &guarded.text);
                if changed {
                    guarded.text = repaired;
                    guarded.problems.push("KAG tag repair".into());
                }
            }
            if matches!(opts.engine, crate::adapter::EngineId::TyranoScript) {
                if let Some(fixed) = crate::tyrano::normalize_tyrano_ui_fragment(
                    &item.text,
                    &guarded.text,
                    opts.target_lang,
                ) {
                    guarded.text = fixed;
                }
                guarded.text =
                    crate::tyrano::preserve_layout_spacing(&item.text, &guarded.text);
            }
            if let Some(reason) = pronoun_suspect(
                &item.text,
                &guarded.text,
                item.speaker.as_deref(),
                opts.glossary,
            ) {
                if !guarded.problems.iter().any(|p| p.starts_with("possible ")) {
                    guarded.problems.push(reason);
                }
            }
            results.push(TranslationResult {
                id: item.id.clone(),
                text: guarded.text,
                problems: guarded.problems,
            });
        }
    }
    results
}

/// Process one batch, splitting recursively when a whole-batch provider
/// denial happens so only the denied string(s) are lost.
fn process_chunk(
    opts: &TranslateOptions,
    chunk: &[TranslateItem],
    control: &TranslateControl,
    on_batch: &mut dyn FnMut(BatchOutcome),
) -> anyhow::Result<()> {
    if chunk.is_empty() {
        return Ok(());
    }
    while control.is_paused() && !control.is_cancelled() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if control.is_cancelled() {
        return Ok(());
    }

    let system = system_for_chunk(opts, chunk);
    let mut chunk_tokens = crate::provider::UsageTokens::default();
    let mut chunk_estimated = false;
    let start = Instant::now();

    let mut outcome = request_chunk(
        opts,
        &system,
        chunk,
        1,
        &mut chunk_tokens,
        &mut chunk_estimated,
    );
    if let Err(e) = &outcome {
        if provider_denial_reason(e).is_none()
            && !is_provider_unreachable(e)
            && !is_rate_limit_error(e)
        {
            eprintln!(
                "[mima] batch of {} retrying after error",
                chunk.len()
            );
            outcome = request_chunk(
                opts,
                &system,
                chunk,
                2,
                &mut chunk_tokens,
                &mut chunk_estimated,
            );
        }
    }

    match outcome {
        Ok(translations) => {
            let results = apply_translations_to_chunk(opts, chunk, &translations);
            let missing: Vec<TranslateItem> = chunk
                .iter()
                .filter(|item| {
                    !results.iter().any(|r| r.id == item.id)
                })
                .cloned()
                .collect();
            record_translate_analytics(
                opts,
                results.len() as u64,
                &chunk_tokens,
                chunk_estimated,
            );
            if !results.is_empty() {
                let sent = results.len();
                eprintln!(
                    "[mima] batch of {} ok in {:.1}s ({}/{} answered)",
                    chunk.len(),
                    start.elapsed().as_secs_f32(),
                    results.len(),
                    chunk.len()
                );
                on_batch(BatchOutcome {
                    results,
                    failed_ids: Vec::new(),
                    denied: Vec::new(),
                    error: None,
                    sent,
                });
            }
            if !missing.is_empty() {
                if chunk.len() == 1 {
                    // A single item returned no usable translation. This is
                    // usually a model content refusal/omission.
                    let item = &chunk[0];
                    on_batch(BatchOutcome {
                        results: Vec::new(),
                        failed_ids: Vec::new(),
                        denied: vec![DeniedTranslation {
                            id: item.id.clone(),
                            source: item.text.clone(),
                            reason: "provider returned no translation (likely content refusal)".into(),
                        }],
                        error: None,
                        sent: 1,
                    });
                } else {
                    process_chunk(opts, &missing, control, on_batch)?;
                }
            }
            Ok(())
        }
        Err(e) => {
            if is_provider_unreachable(&e) {
                record_translate_analytics(opts, 0, &chunk_tokens, chunk_estimated);
                return Err(e);
            }
            if is_rate_limit_error(&e) {
                record_translate_analytics(opts, 0, &chunk_tokens, chunk_estimated);
                eprintln!(
                    "[mima] batch of {} stopped by rate limit: {e}",
                    chunk.len()
                );
                return Err(e);
            }
            if let Some(reason) = provider_denial_reason(&e) {
                record_translate_analytics(opts, 0, &chunk_tokens, chunk_estimated);
                if chunk.len() > 1 {
                    let mid = chunk.len() / 2;
                    eprintln!(
                        "[mima] provider denied a batch of {} — splitting to isolate the blocked string",
                        chunk.len()
                    );
                    process_chunk(opts, &chunk[..mid], control, on_batch)?;
                    process_chunk(opts, &chunk[mid..], control, on_batch)?;
                } else {
                    let item = &chunk[0];
                    eprintln!(
                        "[mima] provider denied string {}: {}",
                        item.id, reason
                    );
                    on_batch(BatchOutcome {
                        results: Vec::new(),
                        failed_ids: Vec::new(),
                        denied: vec![DeniedTranslation {
                            id: item.id.clone(),
                            source: item.text.clone(),
                            reason,
                        }],
                        error: None,
                        sent: 1,
                    });
                }
                return Ok(());
            }
            record_translate_analytics(opts, 0, &chunk_tokens, chunk_estimated);
            eprintln!(
                "[mima] batch of {} FAILED after {:.1}s: {e}",
                chunk.len(),
                start.elapsed().as_secs_f32()
            );
            on_batch(BatchOutcome {
                results: Vec::new(),
                failed_ids: chunk.iter().map(|i| i.id.clone()).collect(),
                denied: Vec::new(),
                error: Some(short_preview(&e.to_string(), 300)),
                sent: chunk.len(),
            });
            Ok(())
        }
    }
}

