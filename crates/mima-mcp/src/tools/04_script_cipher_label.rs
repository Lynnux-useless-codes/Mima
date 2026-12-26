fn script_cipher_label(modes: &[u8]) -> Option<String> {
    if modes.is_empty() {
        return None;
    }
    Some(
        modes
            .iter()
            .map(|mode| match mode {
                1 => "mode 1 (UTF-16LE bit permutation)".to_string(),
                other => format!("mode {other} (unsupported)"),
            })
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn get_encryption_info(args: &Value) -> Result<Value, String> {
    let (root, engine) = encryption_target(args)?;
    let root_str = root.to_string_lossy().into_owned();
    match engine {
        mima_core::EngineId::Kirikiri => {
            let info = mima_core::inspect_kirikiri_encryption(&root);
            let encrypted = info.protected;
            let cipher = script_cipher_label(&info.script_cipher_modes);
            let unsupported_mode = info.script_cipher_modes.iter().any(|&mode| mode != 1);
            let supported = !unsupported_mode;
            let archives: Vec<Value> = info
                .archives
                .iter()
                .map(|archive| {
                    json!({
                        "name": archive.name,
                        "readable": archive.readable,
                        "protected": archive.protected,
                        "marker": archive.marker,
                        "entries": archive.entries,
                        "protected_entries": archive.protected_entries,
                        "protected_scripts": archive.protected_scripts,
                        "protected_assets": archive.protected_assets,
                        "script_cipher": script_cipher_label(&archive.script_cipher_modes),
                        "script_cipher_modes": archive.script_cipher_modes,
                    })
                })
                .collect();
            Ok(json!({
                "path": root_str,
                "engine": engine.label(),
                "encrypted": encrypted,
                "encryption_type": if encrypted { Some("Protected XP3") } else { None },
                "read_supported": supported,
                "write_supported": supported,
                "decrypt_on_read": encrypted && supported,
                "reencrypt_on_write": encrypted && supported,
                "script_cipher": cipher,
                "details": {
                    "scheme": if encrypted { Some("Protected XP3") } else { None },
                    "outer_cipher": if encrypted {
                        Some("per-entry XOR byte = (adler32 >> 3) & 0xff")
                    } else {
                        None
                    },
                    "script_container": cipher,
                    "xp3dec_filter": root_has_file_i(&root, "xp3dec.tpm"),
                },
                "archives": archives,
                "notes": if encrypted {
                    json!([
                        "Mima decrypts protected payloads on read and re-encrypts modified entries on Apply.",
                        "Archive .sig signature files are left unchanged; a release-script signature check is bypassed when present, but external signature checks may still fail."
                    ])
                } else {
                    json!(["No Protected XP3 encryption detected in root-level archives."])
                },
            }))
        }
        mima_core::EngineId::RpgMakerMv | mima_core::EngineId::RpgMakerMz => {
            let data = mima_core::apply::data_dir(&root).map_err(|e| e.to_string())?;
            let system: Value = std::fs::read_to_string(data.join("System.json"))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            let has_images = system
                .get("hasEncryptedImages")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let has_audio = system
                .get("hasEncryptedAudio")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let key = system
                .get("encryptionKey")
                .and_then(Value::as_str)
                .unwrap_or("");
            let key_present = !key.trim().is_empty();
            let encrypted = has_images || has_audio;
            let supported = !has_images || key_present;
            Ok(json!({
                "path": root_str,
                "engine": engine.label(),
                "encrypted": encrypted,
                "encryption_type": if encrypted {
                    Some("RPG Maker asset encryption")
                } else {
                    None
                },
                "read_supported": supported,
                "write_supported": supported,
                "decrypt_on_read": encrypted && supported,
                "reencrypt_on_write": encrypted && supported,
                "script_cipher": null,
                "details": {
                    "has_encrypted_images": has_images,
                    "has_encrypted_audio": has_audio,
                    "encryption_key_present": key_present,
                    "encryption_key_length": key.chars().count(),
                },
                "archives": [],
                "notes": if encrypted {
                    json!(["Mima reads and rewrites encrypted RPG Maker images using System.json encryptionKey."])
                } else {
                    json!([])
                },
            }))
        }
        mima_core::EngineId::RenPy => Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "read_supported": true,
            "write_supported": true,
            "decrypt_on_read": false,
            "reencrypt_on_write": false,
            "script_cipher": null,
            "details": {},
            "archives": [],
            "notes": ["No archive encryption is handled for Ren'Py projects."],
        })),
        mima_core::EngineId::TyranoScript => Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "read_supported": true,
            "write_supported": true,
            "decrypt_on_read": false,
            "reencrypt_on_write": false,
            "script_cipher": null,
            "details": {},
            "archives": [],
            "notes": ["TyranoScript projects are read from Electron app.asar or loose data/scenario .ks scripts; no archive encryption is applied."],
        })),
        mima_core::EngineId::LiveMaker => Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "read_supported": true,
            "write_supported": true,
            "decrypt_on_read": false,
            "reencrypt_on_write": false,
            "script_cipher": null,
            "details": {},
            "archives": [],
            "notes": ["LiveMaker projects are read from VFF game.dat archives and their compiled .lsb scripts; no protected archive encryption is used."],
        })),
        mima_core::EngineId::Artemis => Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": true,
            "encryption_type": "Artemis PF8 XOR",
            "read_supported": true,
            "write_supported": true,
            "decrypt_on_read": true,
            "reencrypt_on_write": true,
            "script_cipher": null,
            "details": {
                "scheme": "PF8 per-entry XOR with SHA-1 of the directory block",
                "split_archives": true,
            },
            "archives": [],
            "notes": [
                "Artemis PF8 `.pfs` archives (and `.pfs.000`/continuation parts) are decrypted with each archive's directory-derived key.",
                "Apply re-encrypts modified entries and re-keys untouched entries when the directory offsets change."
            ],
        })),
        mima_core::EngineId::Unsupported => {
            Err(format!("no supported game found under {}", root.display()))
        }
    }
}

fn verify_encryption_roundtrip(args: &Value) -> Result<Value, String> {
    let (root, engine) = encryption_target(args)?;
    let root_str = root.to_string_lossy().into_owned();
    if engine != mima_core::EngineId::Kirikiri {
        return Ok(json!({
            "path": root_str,
            "engine": engine.label(),
            "encrypted": false,
            "encryption_type": null,
            "ok": true,
            "protected_entries": 0,
            "script_entries": 0,
            "verified": 0,
            "mismatches": 0,
            "archives": [],
            "message": "Round-trip verification currently checks KiriKiri Protected XP3 archives only.",
        }));
    }
    let archive = str_arg(args, "archive")?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let report =
        mima_core::verify_kirikiri_roundtrip(&root, archive.as_deref()).map_err(|e| e.to_string())?;
    let info = mima_core::inspect_kirikiri_encryption(&root);
    let encrypted = report.protected_entries > 0 || info.protected;
    let archives: Vec<Value> = report
        .archives
        .iter()
        .map(|archive| {
            json!({
                "name": archive.name,
                "readable": archive.readable,
                "error": archive.error,
                "protected_entries": archive.protected_entries,
                "script_entries": archive.script_entries,
                "verified": archive.verified,
                "mismatches": archive.mismatches,
            })
        })
        .collect();
    Ok(json!({
        "path": root_str,
        "engine": engine.label(),
        "encrypted": encrypted,
        "encryption_type": if encrypted { Some("Protected XP3") } else { None },
        "ok": report.ok,
        "protected_entries": report.protected_entries,
        "script_entries": report.script_entries,
        "verified": report.verified,
        "mismatches": report.mismatch_count,
        "archives": archives,
        "message": if report.protected_entries == 0 {
            "No protected XP3 entries found to verify."
        } else if report.ok {
            "All protected entries round-tripped byte-exactly."
        } else {
            "Protected-entry round-trip verification found mismatches."
        },
    }))
}

// ─── Tools ───────────────────────────────────────────────────────────────

fn list_projects(args: &Value) -> Result<Value, String> {
    let refresh = bool_arg(args, "refresh", false)?;
    let projects = store::projects()?;

    let mut rows = Vec::with_capacity(projects.len());
    for project in &projects {
        let loaded = if refresh {
            store::load_table(project).ok()
        } else {
            None
        };

        let row = match loaded {
            Some(table) => {
                let stats = store::totals(&table.table);
                json!({
                    "id": project.id,
                    "name": project.name,
                    "path": project.path,
                    "engine": project.engine,
                    "encryption": project.encryption,
                    "encryption_info": project_encryption_info(project.encryption.as_deref()),
                    "string_count": stats.strings,
                    "translated": stats.translated,
                    "untranslated": stats.untranslated,
                    "percent": stats.percent,
                    "cache_available": true,
                    "counts_source": "strings.jsonl",
                    "extracting": store::is_extracting(&project.path),
                    "source_language": project.source_lang,
                    "target_language": project.target_lang,
                    "style": project.style,
                    "translate_plugins": project.translate_plugins,
                    "force_tyrano_replace": project.force_tyrano_replace,
                })
            }
            None => json!({
                "id": project.id,
                "name": project.name,
                "path": project.path,
                "engine": project.engine,
                "encryption": project.encryption,
                "encryption_info": project_encryption_info(project.encryption.as_deref()),
                "string_count": project.strings,
                "translated": project.translated,
                "untranslated": project.strings.saturating_sub(project.translated),
                "percent": store::percent(project.translated, project.strings),
                "cache_available": store::cache_exists(project),
                "counts_source": "projects.json",
                "extracting": store::is_extracting(&project.path),
                "source_language": project.source_lang,
                "target_language": project.target_lang,
                "style": project.style,
                "translate_plugins": project.translate_plugins,
                "force_tyrano_replace": project.force_tyrano_replace,
            }),
        };
        rows.push(row);
    }

    Ok(json!({
        "count": rows.len(),
        "projects": rows,
        "hint": "Pass a project id (or a unique name/path substring) as `project` to get_project, list_files, get_file, search_strings, or the translate_* tools.",
    }))
}

