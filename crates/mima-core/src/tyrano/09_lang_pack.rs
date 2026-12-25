// Build a TyranoScript `data/others/lang/mima.json` language pack from Mima's
// translation keys. Entries the official `convertLang` cannot express
// (`[eval]`/`[iscript]` literals, ruby-expanded lines, or tag-mismatched
// translations) are returned as direct-patch fallback translations.

pub(crate) fn tyrano_supports_lang_pack(root: &Path) -> bool {
    let Some(kag) = read_tyrano_config_text(root, "tyrano/plugins/kag/kag.js") else {
        return false;
    };
    let Some(tag_system) =
        read_tyrano_config_text(root, "tyrano/plugins/kag/kag.tag_system.js")
    else {
        return false;
    };
    kag.contains("convertLang")
        && kag.contains("loadLang")
        && kag.contains("data/others/lang")
        && tag_system.contains("lang_set")
}

pub(crate) enum TyranoLangTarget {
    Asar {
        archive_rel: String,
        internal: String,
    },
    Loose {
        rel: String,
    },
}

pub(crate) struct TyranoLangPackPlan {
    pub(crate) json: Vec<u8>,
    pub(crate) applied: usize,
    pub(crate) direct_translations: Vec<(String, String)>,
    pub(crate) target: Option<TyranoLangTarget>,
    pub(crate) has_entries: bool,
}

#[derive(Default)]
struct SceneMaps {
    scenario: serde_json::Map<String, Value>,
    tag: serde_json::Map<String, Value>,
}

fn scene_mut<'a>(scenes: &'a mut BTreeMap<String, SceneMaps>, name: &str) -> &'a mut SceneMaps {
    scenes.entry(name.to_string()).or_default()
}

fn insert_tag_value(
    scene: &mut SceneMaps,
    tag_name: &str,
    attr_name: &str,
    source: &str,
    target: &str,
) {
    let tag_entry = scene
        .tag
        .entry(tag_name.to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    let Some(tag_obj) = tag_entry.as_object_mut() else {
        return;
    };
    let attr_entry = tag_obj
        .entry(attr_name.to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    let Some(attr_obj) = attr_entry.as_object_mut() else {
        return;
    };
    attr_obj.insert(source.to_string(), Value::String(target.to_string()));
}

fn language_target(root: &Path) -> Option<TyranoLangTarget> {
    if let Some(archive) = find_tyrano_asar(root) {
        let archive_rel = archive
            .strip_prefix(root)
            .unwrap_or(&archive)
            .to_string_lossy()
            .replace('\\', "/");
        Some(TyranoLangTarget::Asar {
            archive_rel,
            internal: "data/others/lang/mima.json".to_string(),
        })
    } else {
        let (_, prefix) = find_tyrano_loose(root)?;
        Some(TyranoLangTarget::Loose {
            rel: format!("{prefix}data/others/lang/mima.json"),
        })
    }
}

fn load_scenario_lines(root: &Path, label: &str) -> Vec<String> {
    let Ok(bytes) = read_tyrano_label_bytes(root, label) else {
        return Vec::new();
    };
    let (text, _, _) = crate::kirikiri::decode_script(&bytes);
    effective_scenario_lines(&text)
}

pub(crate) fn build_tyrano_lang_pack(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<TyranoLangPackPlan> {
    let sources = load_tyrano_cache_sources(backup_dir);
    let mut scenario_lines: HashMap<String, Vec<String>> = HashMap::new();
    for (key, _) in translations {
        let Some((label, rest)) = key.split_once('#') else {
            continue;
        };
        if rest.starts_with("lang:") || scenario_lines.contains_key(label) {
            continue;
        }
        scenario_lines.insert(label.to_string(), load_scenario_lines(root, label));
    }

    let mut scenes: BTreeMap<String, SceneMaps> = BTreeMap::new();
    let mut charas = serde_json::Map::new();
    let mut direct_translations: Vec<(String, String)> = Vec::new();
    let mut lang_entries: Vec<(String, Vec<String>, String)> = Vec::new();
    let mut applied = 0usize;

    for (key, text) in translations {
        if text.trim().is_empty() {
            continue;
        }
        let Some((label, rest)) = key.split_once('#') else {
            direct_translations.push((key.clone(), text.clone()));
            continue;
        };
        if let Some(lang_path) = rest.strip_prefix("lang:") {
            let parts: Vec<String> = lang_path.split(':').map(str::to_string).collect();
            lang_entries.push((key.clone(), parts, text.clone()));
            continue;
        }
        let Some((line_idx, slot)) = parse_tyrano_slot(rest) else {
            direct_translations.push((key.clone(), text.clone()));
            continue;
        };
        let Some(scenario) = tyrano_scenario_name(label) else {
            direct_translations.push((key.clone(), text.clone()));
            continue;
        };
        let lines = scenario_lines.get(label).map(Vec::as_slice).unwrap_or(&[]);
        let Some(raw_line) = lines.get(line_idx) else {
            direct_translations.push((key.clone(), text.clone()));
            continue;
        };

        match slot {
            TyranoSlot::Whole => {
                let start = crate::kirikiri::message_start(raw_line).unwrap_or(0);
                let raw_suffix = &raw_line[start..];
                let source = sources
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| crate::kirikiri::expand_ruby_c(raw_suffix));
                if raw_suffix != source {
                    direct_translations.push((key.clone(), text.clone()));
                    continue;
                }
                let (src_chunks, src_tags) = split_line_parts(&source);
                let (dst_chunks, dst_tags) = split_line_parts(text);
                if src_tags != dst_tags || src_chunks.len() != dst_chunks.len() {
                    direct_translations.push((key.clone(), text.clone()));
                    continue;
                }
                let mut mapped = false;
                let scene = scene_mut(&mut scenes, &scenario);
                for (src, dst) in src_chunks.iter().zip(dst_chunks.iter()) {
                    if src.is_empty() {
                        continue;
                    }
                    scene
                        .scenario
                        .insert(src.clone(), Value::String(dst.clone()));
                    mapped = true;
                }
                if mapped {
                    applied += 1;
                } else {
                    direct_translations.push((key.clone(), text.clone()));
                }
            }
            TyranoSlot::Attr(attr_name, ordinal) => {
                let Some(ctx) = collect_attr_contexts(raw_line)
                    .into_iter()
                    .find(|c| c.attr_name == attr_name && c.ordinal == ordinal)
                else {
                    direct_translations.push((key.clone(), text.clone()));
                    continue;
                };
                if ctx.value.is_empty() {
                    direct_translations.push((key.clone(), text.clone()));
                    continue;
                }
                let scene = scene_mut(&mut scenes, &scenario);
                insert_tag_value(
                    scene,
                    &ctx.tag_name,
                    &attr_name,
                    &ctx.value,
                    text,
                );
                if ctx.tag_name == "chara_new" && attr_name == "jname" {
                    charas.insert(ctx.value.clone(), Value::String(text.clone()));
                    if let Some(chara) = ctx.chara_name {
                        charas.insert(chara, Value::String(text.clone()));
                    }
                }
                applied += 1;
            }
            TyranoSlot::Expr(..) | TyranoSlot::Js(..) => {
                direct_translations.push((key.clone(), text.clone()));
            }
        }
    }

    let mut word = read_tyrano_lang_word(root);
    let mut word_changed = false;
    for (key, parts, text) in lang_entries {
        if parts.first().map(String::as_str) == Some("word") && parts.len() >= 2 {
            if let Some(word_value) = word.as_mut() {
                if replace_json_string_path(word_value, &parts[1..], &text) {
                    word_changed = true;
                    applied += 1;
                    continue;
                }
            }
        }
        direct_translations.push((key, text));
    }

    let has_entries = !scenes.is_empty() || !charas.is_empty() || word_changed;
    let target = language_target(root);
    if !has_entries || target.is_none() {
        return Ok(TyranoLangPackPlan {
            json: Vec::new(),
            applied: 0,
            direct_translations: translations.to_vec(),
            target: None,
            has_entries: false,
        });
    }

    let mut scenes_out = serde_json::Map::new();
    for (name, scene) in scenes {
        let mut entry = serde_json::Map::new();
        entry.insert("scenario".into(), Value::Object(scene.scenario));
        entry.insert("tag".into(), Value::Object(scene.tag));
        scenes_out.insert(name, Value::Object(entry));
    }
    let mut root_map = serde_json::Map::new();
    root_map.insert("scenes".into(), Value::Object(scenes_out));
    if !charas.is_empty() {
        root_map.insert("charas".into(), Value::Object(charas));
    }
    if word_changed {
        if let Some(word_value) = word {
            root_map.insert("systems".into(), word_value);
        }
    }
    let mut json = serde_json::to_vec_pretty(&Value::Object(root_map))?;
    json.push(b'\n');
    Ok(TyranoLangPackPlan {
        json,
        applied,
        direct_translations,
        target,
        has_entries: true,
    })
}
