fn create_project(args: &Value) -> Result<Value, String> {
    let raw_path = required_str(args, "path")?;
    let path = std::path::PathBuf::from(&raw_path);
    if !path.is_dir() {
        return Err(format!("`path` is not a directory: {raw_path}"));
    }
    let root = store::resolve_game_root(&path);
    let engine = mima_core::detect_engine(&root);
    if engine == mima_core::EngineId::Unsupported {
        return Err(format!(
            "no supported game found under {} (looked for RPG Maker data/System.json, \
             KiriKiri *.xp3 archives, Ren'Py game/ scripts, TyranoScript app.asar / data/scenario/*.ks, \
             LiveMaker game.dat VFF archives, or Artemis PF8 *.pfs archives)",
            root.display()
        ));
    }
    let root_str = root.to_string_lossy().into_owned();
    let encryption = if engine == mima_core::EngineId::Kirikiri {
        mima_core::detect_kirikiri_encryption(&root)
    } else {
        None
    };
    let existing = store::projects()?
        .into_iter()
        .find(|p| same_path(&p.path, &root_str));

    let name = match str_arg(args, "name")? {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => existing
            .as_ref()
            .map(|p| p.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| default_project_name(&root)),
    };
    let source_lang = match str_arg(args, "source_language")? {
        Some(value) => Some(value),
        None => existing.as_ref().and_then(|p| p.source_lang.clone()),
    };
    let target_lang = match str_arg(args, "target_language")? {
        Some(value) => Some(value),
        None => existing.as_ref().and_then(|p| p.target_lang.clone()),
    };
    let style = match str_arg(args, "style")? {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() || value.eq_ignore_ascii_case("default") {
                None
            } else {
                Some(value.to_string())
            }
        }
        None => existing.as_ref().and_then(|p| p.style.clone()),
    };
    let translate_plugins = match args.get("translate_plugins") {
        None | Some(Value::Null) => existing
            .as_ref()
            .map(|p| p.translate_plugins)
            .unwrap_or(false),
        _ => bool_arg(args, "translate_plugins", false)?,
    };
    let force_tyrano_replace = match args.get("force_tyrano_replace") {
        None | Some(Value::Null) => existing
            .as_ref()
            .map(|p| p.force_tyrano_replace)
            .unwrap_or(false),
        _ => bool_arg(args, "force_tyrano_replace", false)?,
    };
    let extract = bool_arg(args, "extract", true)?;
    let wait_seconds = usize_arg(args, "wait_seconds", 20, 0, 600)?;

    let created = existing.is_none();
    let mut entry = store::ProjectEntry {
        id: existing
            .as_ref()
            .map(|p| p.id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(store::new_project_id),
        name,
        path: root_str,
        engine: engine.label().to_string(),
        encryption,
        strings: existing.as_ref().map(|p| p.strings).unwrap_or(0),
        translated: existing.as_ref().map(|p| p.translated).unwrap_or(0),
        source_lang,
        target_lang,
        style,
        translate_plugins,
        force_tyrano_replace,
    };
    store::save_project(&entry)?;

    let mut status = "registered";
    let mut error: Option<String> = None;
    let cache = if extract {
        let cache = store::prepare_cache_path(&entry)
            .ok_or_else(|| "cannot determine the project cache path".to_string())?;
        store::start_extraction(root.clone(), entry.clone())?;
        let ready = store::wait_extraction(
            &entry.path,
            std::time::Duration::from_secs(wait_seconds as u64),
        );
        if let Some(updated) = store::projects()?
            .into_iter()
            .find(|p| p.id == entry.id || p.path == entry.path)
        {
            entry.strings = updated.strings;
            entry.translated = updated.translated;
            entry.encryption = updated.encryption;
        }
        if store::is_extracting(&entry.path) {
            status = "extracting";
        } else if let Some(e) = store::extraction_error(&entry.path) {
            status = "failed";
            error = Some(e);
        } else if cache.is_file() {
            status = "ready";
        } else if ready {
            status = "failed";
            error = Some("extraction finished but no cache was written".into());
        } else {
            status = "extracting";
        }
        Some(cache)
    } else {
        None
    };

    Ok(json!({
        "created": created,
        "status": status,
        "extracted": status == "ready",
        "error": error,
        "project": {
            "id": entry.id,
            "name": entry.name,
            "path": entry.path,
            "engine": entry.engine,
            "encryption": entry.encryption,
            "encryption_info": project_encryption_info(entry.encryption.as_deref()),
            "source_language": entry.source_lang,
            "target_language": entry.target_lang,
            "style": entry.style,
            "translate_plugins": entry.translate_plugins,
            "force_tyrano_replace": entry.force_tyrano_replace,
        },
        "cache": cache.map(|c| c.to_string_lossy().into_owned()),
        "string_count": entry.strings,
        "translated": entry.translated,
        "hint": if status == "extracting" {
            "Extraction is still running in the background. Call list_projects or \
             get_project until this project's `extracting` flag is false."
        } else {
            "Use get_project, list_files, or translate_project with this project id."
        },
    }))
}

fn same_path(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (
        std::fs::canonicalize(a).ok(),
        std::fs::canonicalize(b).ok(),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn default_project_name(root: &std::path::Path) -> String {
    let file = root.file_name().map(|n| n.to_string_lossy().into_owned());
    if matches!(file.as_deref(), Some("www") | Some("Game")) {
        if let Some(parent) = root.parent().and_then(|p| p.file_name()) {
            return parent.to_string_lossy().into_owned();
        }
    }
    file.unwrap_or_else(|| "Project".into())
}

fn get_project(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let include_files = bool_arg(args, "include_files", true)?;
    let glossary = store::glossary_summary(&project);

    match store::load_table(&project) {
        Ok(table) => {
            let stats = store::totals(&table.table);
            let files = store::file_rows(&table.table);
            let mut out = json!({
                "id": project.id,
                "name": project.name,
                "path": project.path,
                "engine": project.engine,
                "encryption": project.encryption,
                "encryption_info": project_encryption_info(project.encryption.as_deref()),
                "cache_available": true,
                "extracting": store::is_extracting(&project.path),
                "cache": cache_info(&table),
                "string_count": stats.strings,
                "translated": stats.translated,
                "untranslated": stats.untranslated,
                "percent": stats.percent,
                "source_chars": stats.source_chars,
                "translation_chars": stats.translation_chars,
                "strings_with_problems": stats.strings_with_problems,
                "by_origin": stats.by_origin,
                "problems": stats.problems,
                "file_count": files.len(),
                "glossary": glossary,
                "translation_settings": store::settings_summary(),
                "project_translation": store::project_translation(&project),
            });
            if include_files {
                out["files"] = json!(files);
            }
            Ok(out)
        }
        Err(note) => Ok(json!({
            "id": project.id,
            "name": project.name,
            "path": project.path,
            "engine": project.engine,
            "encryption": project.encryption,
            "encryption_info": project_encryption_info(project.encryption.as_deref()),
            "cache_available": false,
            "extracting": store::is_extracting(&project.path),
            "string_count": project.strings,
            "translated": project.translated,
            "untranslated": project.strings.saturating_sub(project.translated),
            "percent": store::percent(project.translated, project.strings),
            "counts_source": "projects.json",
            "glossary": glossary,
            "translation_settings": store::settings_summary(),
            "project_translation": store::project_translation(&project),
            "note": note,
        })),
    }
}

fn list_files(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let (offset, limit) = pagination(args)?;
    let sort = str_arg(args, "sort")?.unwrap_or_else(|| "name".into());
    if !matches!(sort.as_str(), "name" | "untranslated" | "size") {
        return Err("`sort` must be one of: name, untranslated, size".into());
    }

    let table = store::load_table(&project)?;
    let mut rows = store::file_rows(&table.table);
    match sort.as_str() {
        "untranslated" => rows.sort_by(|a, b| {
            b.untranslated
                .cmp(&a.untranslated)
                .then_with(|| a.file.cmp(&b.file))
        }),
        "size" => rows.sort_by(|a, b| b.strings.cmp(&a.strings).then_with(|| a.file.cmp(&b.file))),
        _ => {}
    }

    let (start, end) = slice_bounds(rows.len(), offset, limit);
    let has_more = end < rows.len();
    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "file_count": rows.len(),
        "sort": sort,
        "offset": offset,
        "limit": limit,
        "returned": end - start,
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "files": &rows[start..end],
    }))
}

fn translate_project(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let only_untranslated = bool_arg(args, "only_untranslated", true)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_project(loaded.table.as_ref(), only_untranslated);
    let scope = if only_untranslated {
        "project (untranslated strings)".to_string()
    } else {
        "project (all strings)".to_string()
    };
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translate_files(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let files = string_array_arg(args, "files")?
        .filter(|files| !files.is_empty())
        .ok_or_else(|| "`files` must list at least one file".to_string())?;
    let only_untranslated = bool_arg(args, "only_untranslated", true)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_files(loaded.table.as_ref(), &files, only_untranslated)?;
    let scope = format!(
        "files: {}{}",
        files.join(", "),
        if only_untranslated {
            " (untranslated strings)"
        } else {
            " (all strings)"
        }
    );
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translate_strings(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let file = required_str(args, "file")?;
    let ranges = line_ranges_arg(args, "lines")?;
    let keys = string_array_arg(args, "keys")?.unwrap_or_default();
    let skip_translated = bool_arg(args, "skip_translated", false)?;
    let instruction = str_arg(args, "instruction")?;
    let loaded = store::load_table(&project)?;
    let indices = select_strings(
        loaded.table.as_ref(),
        &file,
        &ranges,
        &keys,
        skip_translated,
    )?;
    if indices.is_empty() {
        return Ok(json!({
            "status": "nothing-to-do",
            "targets": 0,
            "message": "The selected strings are already translated.",
        }));
    }
    let scope = format!(
        "strings: {file} ({} selected{})",
        indices.len(),
        if skip_translated {
            ", untranslated only"
        } else {
            ""
        }
    );
    crate::jobs::start(
        &project,
        loaded.table.as_ref(),
        &loaded.cache_path,
        indices,
        scope,
        instruction,
    )
}

fn translation_status(args: &Value) -> Result<Value, String> {
    crate::jobs::status(str_arg(args, "job")?.as_deref())
}

