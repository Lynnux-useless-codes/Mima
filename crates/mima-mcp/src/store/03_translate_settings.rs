pub fn translate_settings() -> TranslateSettings {
    let mut settings = TranslateSettings {
        ai: ProviderConfig::ollama("http://127.0.0.1:11434", "gemma4:12b"),
        source_lang: "Japanese".into(),
        target_lang: "English".into(),
        think: false,
        batch_size: 15,
        style: "default".into(),
    };

    let Some(path) = config_dir().map(|dir| dir.join("settings.json")) else {
        return settings;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return settings;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return settings;
    };

    let provider = value
        .get("provider")
        .and_then(Value::as_str)
        .map(AiProvider::parse)
        .unwrap_or_default();
    match provider {
        AiProvider::Ollama => {
            let mut host = value
                .get("ollama_host")
                .and_then(Value::as_str)
                .unwrap_or("http://127.0.0.1")
                .to_string();
            let mut port = value
                .get("ollama_port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(11434);
            // Legacy settings sometimes stored the port inside the host string.
            if let Some(idx) = host.rfind(':') {
                if let Ok(embedded) = host[idx + 1..].parse::<u16>() {
                    port = embedded;
                    host.truncate(idx);
                }
            }
            let mut model = "gemma4:12b".to_string();
            if let Some(value) = value.get("model").and_then(Value::as_str) {
                if !value.trim().is_empty() {
                    model = value.to_string();
                }
            }
            settings.ai = ProviderConfig::ollama(format!("{host}:{port}"), model);
        }
        AiProvider::OpenCode => {
            let endpoint = value
                .get("opencode_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let password = value
                .get("opencode_password")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let model = value
                .get("opencode_model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            settings.ai = ProviderConfig::opencode(endpoint, password, model);
        }
        AiProvider::Claude => {
            let endpoint = value
                .get("claude_url")
                .and_then(Value::as_str)
                .unwrap_or("https://api.anthropic.com")
                .to_string();
            let api_key = value
                .get("claude_api_key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let model = value
                .get("claude_model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            settings.ai = ProviderConfig::claude(endpoint, api_key, model);
        }
    }
    if let Some(lang) = value.get("source_lang").and_then(Value::as_str) {
        settings.source_lang = lang.to_string();
    }
    if let Some(lang) = value.get("target_lang").and_then(Value::as_str) {
        settings.target_lang = lang.to_string();
    }
    if let Some(think) = value.get("think").and_then(Value::as_bool) {
        settings.think = think;
    }
    if let Some(batch) = value.get("batch_size").and_then(Value::as_u64) {
        settings.batch_size = usize::try_from(batch).unwrap_or(15).max(1);
    }
    if let Some(style) = value.get("style").and_then(Value::as_str) {
        if !style.trim().is_empty() {
            settings.style = style.to_string();
        }
    }
    settings
}

pub fn engine_for(project: &ProjectEntry) -> EngineId {
    let engine = project.engine.to_lowercase();
    if engine.contains("kirikiri") {
        EngineId::Kirikiri
    } else if engine.contains("ren'py") || engine.contains("renpy") {
        EngineId::RenPy
    } else if engine.contains("tyrano") {
        EngineId::TyranoScript
    } else if engine.contains("livemaker") || engine.contains("live maker") {
        EngineId::LiveMaker
    } else if engine.contains("artemis") {
        EngineId::Artemis
    } else if engine.contains("mz") {
        EngineId::RpgMakerMz
    } else if engine.contains("mv") {
        EngineId::RpgMakerMv
    } else {
        EngineId::Unsupported
    }
}

/// Effective translation settings for this project plus its raw overrides.
pub fn project_translation(project: &ProjectEntry) -> Value {
    let settings = translate_settings();
    let source = project
        .source_lang
        .clone()
        .unwrap_or(settings.source_lang);
    let target = project
        .target_lang
        .clone()
        .unwrap_or(settings.target_lang);
    let style = project.style.clone().unwrap_or(settings.style);
    json!({
        "source_language": source,
        "target_language": target,
        "style": style,
        "translate_plugins": project.translate_plugins,
        "force_tyrano_replace": project.force_tyrano_replace,
        "overrides": {
            "source_language": project.source_lang,
            "target_language": project.target_lang,
            "style": project.style,
            "translate_plugins": project.translate_plugins,
            "force_tyrano_replace": project.force_tyrano_replace,
        }
    })
}

pub fn load_prompt_template(engine: EngineId) -> Option<String> {
    let name = match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => "rpgmaker.txt",
        EngineId::Kirikiri => "kirikiri.txt",
        EngineId::RenPy => "renpy.txt",
        EngineId::TyranoScript => "tyrano.txt",
        EngineId::LiveMaker => "livemaker.txt",
        EngineId::Artemis => "artemis.txt",
        EngineId::Unsupported => "generic.txt",
    };
    config_dir()
        .map(|dir| dir.join("prompts").join(name))
        .filter(|path| path.is_file())
        .and_then(|path| std::fs::read_to_string(path).ok())
}

// ─── Statistics ──────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, Serialize)]
pub struct ByOrigin {
    pub none: usize,
    pub machine: usize,
    pub edited: usize,
    pub adopted: usize,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub strings: usize,
    pub translated: usize,
    pub untranslated: usize,
    pub percent: f64,
    pub source_chars: usize,
    pub translation_chars: usize,
    pub by_origin: ByOrigin,
    pub strings_with_problems: usize,
    pub problems: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileStats {
    pub file: String,
    pub strings: usize,
    pub translated: usize,
    pub untranslated: usize,
    pub percent: f64,
    pub source_chars: usize,
    pub translation_chars: usize,
    pub machine: usize,
    pub edited: usize,
    pub adopted: usize,
    pub strings_with_problems: usize,
}

impl Stats {
    fn add(&mut self, s: &GameString) {
        self.strings += 1;
        self.source_chars += s.source.chars().count();

        let translated = s
            .translation
            .as_deref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
        if translated {
            self.translated += 1;
            self.translation_chars += s
                .translation
                .as_deref()
                .map(|t| t.chars().count())
                .unwrap_or(0);
        } else {
            self.untranslated += 1;
        }

        match s.origin {
            Origin::None => self.by_origin.none += 1,
            Origin::Machine => self.by_origin.machine += 1,
            Origin::Edited => self.by_origin.edited += 1,
            Origin::Adopted => self.by_origin.adopted += 1,
        }

        if !s.problems.is_empty() {
            self.strings_with_problems += 1;
        }
        for problem in &s.problems {
            *self.problems.entry(problem.clone()).or_insert(0) += 1;
        }
    }

    fn finish(mut self) -> Self {
        self.percent = percent(self.translated, self.strings);
        self
    }
}

pub fn percent(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((part as f64) * 1000.0 / total as f64).round() / 10.0
    }
}

pub fn totals(table: &StringTable) -> Stats {
    let mut stats = Stats::default();
    for s in &table.strings {
        stats.add(s);
    }
    stats.finish()
}

/// The source file part of a string key (`Map001.json#e1/p0/i3` → `Map001.json`).
pub fn file_of(key: &str) -> &str {
    key.split('#').next().unwrap_or(key)
}

pub fn file_stats(table: &StringTable) -> BTreeMap<String, Stats> {
    let mut map: BTreeMap<String, Stats> = BTreeMap::new();
    for s in &table.strings {
        map.entry(file_of(&s.key).to_string()).or_default().add(s);
    }
    for stats in map.values_mut() {
        let done = std::mem::take(stats);
        *stats = done.finish();
    }
    map
}

pub fn file_rows(table: &StringTable) -> Vec<FileStats> {
    file_stats(table)
        .into_iter()
        .map(|(file, stats)| file_row(file, &stats))
        .collect()
}

pub fn file_row(file: String, stats: &Stats) -> FileStats {
    FileStats {
        file,
        strings: stats.strings,
        translated: stats.translated,
        untranslated: stats.untranslated,
        percent: stats.percent,
        source_chars: stats.source_chars,
        translation_chars: stats.translation_chars,
        machine: stats.by_origin.machine,
        edited: stats.by_origin.edited,
        adopted: stats.by_origin.adopted,
        strings_with_problems: stats.strings_with_problems,
    }
}

pub fn file_names(table: &StringTable) -> BTreeSet<String> {
    table
        .strings
        .iter()
        .map(|s| file_of(&s.key).to_string())
        .collect()
}

/// Resolve a file name: exact, case-insensitive, then unique suffix.
pub fn resolve_file(table: &StringTable, query: &str) -> Result<String, String> {
    let query = query.trim();
    let query = query.split('#').next().unwrap_or(query);
    let names = file_names(table);

    if names.contains(query) {
        return Ok(query.to_string());
    }

    let lower = query.to_lowercase();
    let exact_ci: Vec<&String> = names.iter().filter(|n| n.to_lowercase() == lower).collect();
    match exact_ci.as_slice() {
        [one] => return Ok((*one).clone()),
        [] => {}
        _ => return Err(ambiguous_file(query, &exact_ci)),
    }

    let suffix: Vec<&String> = names
        .iter()
        .filter(|n| n.to_lowercase().ends_with(&lower))
        .collect();
    match suffix.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "File `{query}` is not part of this project. Known files ({}): {}",
            names.len(),
            names
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Err(ambiguous_file(query, &suffix)),
    }
}

fn ambiguous_file(query: &str, hits: &[&String]) -> String {
    format!(
        "File `{query}` is ambiguous. Matches: {}",
        hits.iter()
            .take(20)
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

// ─── Glossary ────────────────────────────────────────────────────────────

