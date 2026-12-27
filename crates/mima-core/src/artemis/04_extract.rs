// Extraction of Artemis dialogue, choices, speaker names, and UI literals.

fn push_string(
    out: &mut Vec<GameString>,
    key: String,
    source: String,
    speaker: Option<String>,
) {
    let keep = crate::artemis::keep_tokens(&source);
    out.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep,
        problems: Vec::new(),
        speaker,
    });
}

fn is_windows_table(norm_name: &str) -> bool {
    let lower = norm_name.to_ascii_lowercase();
    lower.starts_with("system/table/list_windows") && lower.ends_with(".tbl")
}

pub fn extract_artemis(root: &Path) -> Result<StringTable> {
    let archives = find_archives(root);
    if archives.is_empty() {
        bail!("no Artemis PF8 archive found in {}", root.display());
    }
    let mut strings: Vec<GameString> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut unique_names: Vec<(String, String)> = Vec::new();
    let mut processed = 0usize;

    for archive in &archives {
        let archive_rel = archive_label(root, &archive.path);
        let mut indices: Vec<usize> = (0..archive.entries.len()).collect();
        indices.sort_by(|&a, &b| archive.entries[a].norm_name.cmp(&archive.entries[b].norm_name));
        for idx in indices {
            let entry = &archive.entries[idx];
            let lower = entry.norm_name.to_ascii_lowercase();
            let kind = if lower.ends_with(".ast") {
                "ast"
            } else if is_windows_table(&entry.norm_name) {
                "tbl"
            } else if lower.ends_with(".lua") {
                "lua"
            } else {
                continue;
            };
            let bytes = match archive.read_entry(entry) {
                Ok(bytes) => bytes,
                Err(e) => {
                    eprintln!("[mima] artemis: skip {}: {e}", entry.name);
                    continue;
                }
            };
            let src = match String::from_utf8(bytes) {
                Ok(src) => src,
                Err(_) => {
                    eprintln!("[mima] artemis: skip non-UTF-8 script {}", entry.name);
                    continue;
                }
            };
            let lex = lex_lua(&src);
            let label = format!("{archive_rel}/{}", entry.norm_name);
            match kind {
                "ast" => {
                    let scan = match scan_ast(&src) {
                        Ok(scan) => scan,
                        Err(e) => {
                            eprintln!("[mima] artemis: skip {}: {e}", entry.name);
                            continue;
                        }
                    };
                    processed += 1;
                    for dialogue in scan.dialogue {
                        if let Some(s) = lex.strings.get(dialogue.ord) {
                            if has_japanese(&s.value) {
                                push_string(
                                    &mut strings,
                                    format!("{label}#s:{}", dialogue.ord),
                                    s.value.clone(),
                                    dialogue.speaker,
                                );
                            }
                        }
                    }
                    for ord in scan.names {
                        if let Some(s) = lex.strings.get(ord) {
                            if has_japanese(&s.value)
                                && seen_names.insert(s.value.clone())
                            {
                                unique_names.push((
                                    format!("{label}#name:{ord}"),
                                    s.value.clone(),
                                ));
                            }
                        }
                    }
                }
                "tbl" => {
                    processed += 1;
                    for ord in tbl_string_ordinals(&lex) {
                        if let Some(s) = lex.strings.get(ord) {
                            push_string(
                                &mut strings,
                                format!("{label}#s:{ord}"),
                                s.value.clone(),
                                None,
                            );
                        }
                    }
                }
                "lua" => {
                    processed += 1;
                    for ord in lua_string_ordinals(&lex) {
                        if let Some(s) = lex.strings.get(ord) {
                            push_string(
                                &mut strings,
                                format!("{label}#s:{ord}"),
                                s.value.clone(),
                                None,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if processed == 0 {
        bail!(
            "no readable Artemis .ast, list_windows*.tbl, or .lua scripts found in {}",
            root.display()
        );
    }
    for (key, source) in unique_names {
        push_string(&mut strings, key, source, None);
    }
    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "Artemis".into(),
        language: "ja".into(),
        encryption: None,
        strings,
    })
}
