fn translation_cancel(args: &Value) -> Result<Value, String> {
    crate::jobs::cancel(str_arg(args, "job")?.as_deref())
}

fn get_file(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let file_query = required_str(args, "file")?;
    let (offset, limit) = pagination(args)?;
    let untranslated_only = bool_arg(args, "untranslated_only", false)?;
    let include_keep = bool_arg(args, "include_keep", false)?;
    let needle = str_arg(args, "query")?
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    let table = store::load_table(&project)?;
    let file = store::resolve_file(&table.table, &file_query)?;
    let stats = store::file_stats(&table.table)
        .remove(&file)
        .ok_or_else(|| format!("file `{file}` has no strings"))?;
    let lines = line_numbers(&table.table);

    let matches: Vec<usize> = table
        .table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| store::file_of(&s.key) == file)
        .filter(|(_, s)| !untranslated_only || !is_translated(s))
        .filter(|(_, s)| match &needle {
            Some(q) => {
                s.source.to_lowercase().contains(q)
                    || s.translation
                        .as_deref()
                        .map(|t| t.to_lowercase().contains(q))
                        .unwrap_or(false)
            }
            None => true,
        })
        .map(|(index, _)| index)
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let strings: Vec<Value> = matches[start..end]
        .iter()
        .map(|&index| string_json(&table.table.strings[index], lines[index], include_keep))
        .collect();
    let has_more = end < matches.len();

    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "file": file,
        "summary": stats,
        "filtered_total": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": strings.len(),
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "strings": strings,
    }))
}

fn search_strings(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let query = required_str(args, "query")?;
    let (offset, limit) = pagination(args)?;
    let fields = str_arg(args, "fields")?.unwrap_or_else(|| "both".into());
    if !matches!(fields.as_str(), "both" | "source" | "translation") {
        return Err("`fields` must be one of: both, source, translation".into());
    }
    let include_keep = bool_arg(args, "include_keep", false)?;

    let table = store::load_table(&project)?;
    let file_filter = match str_arg(args, "file")? {
        Some(f) if !f.trim().is_empty() => Some(store::resolve_file(&table.table, &f)?),
        _ => None,
    };
    let lines = line_numbers(&table.table);

    let needle = query.to_lowercase();
    let search_source = fields != "translation";
    let search_translation = fields != "source";

    let matches: Vec<usize> = table
        .table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| match &file_filter {
            Some(file) => store::file_of(&s.key) == file,
            None => true,
        })
        .filter(|(_, s)| {
            (search_source && s.source.to_lowercase().contains(&needle))
                || (search_translation
                    && s.translation
                        .as_deref()
                        .map(|t| t.to_lowercase().contains(&needle))
                        .unwrap_or(false))
        })
        .map(|(index, _)| index)
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let strings: Vec<Value> = matches[start..end]
        .iter()
        .map(|&index| string_json(&table.table.strings[index], lines[index], include_keep))
        .collect();
    let has_more = end < matches.len();

    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "query": query,
        "fields": fields,
        "file": file_filter,
        "total_matches": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": strings.len(),
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "matches": strings,
    }))
}

fn get_glossary(args: &Value) -> Result<Value, String> {
    let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
    let (offset, limit) = pagination(args)?;
    let needle = str_arg(args, "query")?
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    let glossary = store::load_glossary(&project)?;
    let matches: Vec<&mima_core::GlossaryEntry> = glossary
        .entries
        .iter()
        .filter(|entry| match &needle {
            Some(q) => {
                entry.source.to_lowercase().contains(q) || entry.target.to_lowercase().contains(q)
            }
            None => true,
        })
        .collect();

    let (start, end) = slice_bounds(matches.len(), offset, limit);
    let has_more = end < matches.len();
    Ok(json!({
        "project": { "id": project.id, "name": project.name },
        "total_entries": glossary.entries.len(),
        "filtered_total": matches.len(),
        "offset": offset,
        "limit": limit,
        "returned": end - start,
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "entries": &matches[start..end],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(key: &str, source: &str, translation: Option<&str>) -> GameString {
        GameString {
            key: key.into(),
            source: source.into(),
            translation: translation.map(str::to_string),
            origin: if translation.is_some() {
                Origin::Machine
            } else {
                Origin::None
            },
            keep: Vec::new(),
            problems: Vec::new(),
            speaker: None,
        }
    }

    fn table() -> StringTable {
        StringTable {
            strings: vec![
                string("Actors.json#1/name", "Alice", None),
                string("Actors.json#1/profile", "Hero", Some("Hero EN")),
                string("Items.json#1/name", "Potion", None),
                string("Items.json#1/desc", "Heals", None),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn create_project_registers_and_extracts() {
        let base = std::env::temp_dir().join(format!(
            "mima-mcp-create-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let home = base.join("home");
        let game = base.join("Game").join("www");
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::create_dir_all(game.join("js")).unwrap();
        std::fs::write(
            game.join("data").join("System.json"),
            r#"{"gameTitle":"ゲーム","terms":{"basic":["攻撃"]}}"#,
        )
        .unwrap();
        std::fs::write(game.join("js").join("rpg_core.js"), "// core").unwrap();

        let old_home = std::env::var_os("HOME");
        std::env::set_var("HOME", &home);
        let first = create_project(&json!({
            "path": game.to_string_lossy(),
            "name": "Test Game"
        }));
        let second = create_project(&json!({
            "path": game.to_string_lossy(),
            "target_language": "French"
        }));
        if let Some(old) = &old_home {
            std::env::set_var("HOME", old);
        } else {
            std::env::remove_var("HOME");
        }

        let first = first.unwrap();
        assert_eq!(first["created"], true);
        assert_eq!(first["project"]["name"], "Test Game");
        assert_eq!(first["project"]["engine"], "RPG Maker MV");
        assert_eq!(first["project"]["encryption_info"]["encrypted"], false);
        assert_eq!(first["project"]["encryption_info"]["read_supported"], true);
        assert!(first["string_count"].as_u64().unwrap() >= 2);
        assert!(std::path::Path::new(first["cache"].as_str().unwrap()).is_file());

        let second = second.unwrap();
        assert_eq!(second["created"], false);
        assert_eq!(second["project"]["id"], first["project"]["id"]);
        assert_eq!(second["project"]["name"], "Test Game");
        assert_eq!(second["project"]["target_language"], "French");
        assert_eq!(second["string_count"], first["string_count"]);

        let index = home.join(".config/Mima/projects.json");
        let entries: Vec<store::ProjectEntry> =
            serde_json::from_str(&std::fs::read_to_string(index).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, first["project"]["id"].as_str().unwrap());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn encryption_info_tools_are_exposed_and_inspect_paths() {
        let base = std::env::temp_dir().join(format!(
            "mima-mcp-encryption-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let game = base.join("Game");
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::create_dir_all(game.join("js")).unwrap();
        std::fs::write(
            game.join("data").join("System.json"),
            r#"{"gameTitle":"Game","hasEncryptedImages":true,"hasEncryptedAudio":false,"encryptionKey":"00112233445566778899aabbccddeeff"}"#,
        )
        .unwrap();
        std::fs::write(game.join("js").join("rpg_core.js"), "// core").unwrap();

        let defs = definitions();
        let names: Vec<&str> = defs
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert!(names.contains(&"get_encryption_info"));
        assert!(names.contains(&"verify_encryption_roundtrip"));

        let info = get_encryption_info(&json!({"path": game.to_string_lossy()})).unwrap();
        assert_eq!(info["engine"], "RPG Maker MV");
        assert_eq!(info["encrypted"], true);
        assert_eq!(info["read_supported"], true);
        assert_eq!(info["write_supported"], true);
        assert_eq!(info["details"]["has_encrypted_images"], true);
        assert_eq!(info["details"]["encryption_key_present"], true);

        let verify =
            verify_encryption_roundtrip(&json!({"path": game.to_string_lossy()})).unwrap();
        assert_eq!(verify["ok"], true);
        assert!(verify["message"]
            .as_str()
            .unwrap()
            .contains("KiriKiri"));

        let protected = project_encryption_info(Some("Protected XP3"));
        assert_eq!(protected["encrypted"], true);
        assert_eq!(protected["type"], "Protected XP3");
        assert_eq!(protected["decrypt_on_read"], true);
        assert_eq!(protected["reencrypt_on_write"], true);
        let plain = project_encryption_info(None);
        assert_eq!(plain["encrypted"], false);
        assert_eq!(plain["decrypt_on_read"], false);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn line_numbers_restart_for_each_file() {
        assert_eq!(line_numbers(&table()), vec![1, 2, 1, 2]);
    }

    #[test]
    fn line_ranges_accept_ranges_and_numbers() {
        let args = json!({"lines": ["5-9", "12", 3]});
        assert_eq!(
            line_ranges_arg(&args, "lines").unwrap(),
            vec![(5, 9), (12, 12), (3, 3)]
        );
        let args = json!({"lines": ["5 to 9", "12..14"]});
        assert_eq!(
            line_ranges_arg(&args, "lines").unwrap(),
            vec![(5, 9), (12, 14)]
        );
        assert!(line_ranges_arg(&json!({"lines": ["9-5"]}), "lines").is_err());
        assert!(line_ranges_arg(&json!({"lines": ["0"]}), "lines").is_err());
    }

    #[test]
    fn select_strings_by_line_and_key() {
        let t = table();
        let by_line = select_strings(&t, "Actors.json", &[(1, 1)], &[], false).unwrap();
        assert_eq!(by_line, vec![0]);

        let by_key =
            select_strings(&t, "Items.json", &[], &["Items.json#1/desc".into()], false).unwrap();
        assert_eq!(by_key, vec![3]);

        let skip = select_strings(&t, "Actors.json", &[(1, 2)], &[], true).unwrap();
        assert_eq!(skip, vec![0]);

        assert!(select_strings(&t, "Actors.json", &[], &["missing".into()], false).is_err());
    }
}
