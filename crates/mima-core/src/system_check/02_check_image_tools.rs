fn check_image_tools() -> Vec<CheckItem> {
    let mut items = Vec::new();
    match launcher::find_tool("fc-list") {
        Ok(fc_list) => {
            let output = Command::new(&fc_list)
                .args(["-f", "%{family}\n", ":lang=ja"])
                .output();
            let families: Vec<String> = output
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .filter_map(|line| line.split(',').next())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if families.is_empty() {
                items.push(item(
                    "cjk-font",
                    IMAGE_CATEGORY,
                    "Japanese/CJK font",
                    CheckStatus::Warning,
                    "fontconfig found no Japanese-capable system font.",
                    Some("Install Noto Sans CJK JP (or another Japanese font). Image text Apply may fail unless the game ships its own font."),
                ));
            } else {
                let mut shown: Vec<String> = families
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                shown.sort();
                items.push(item(
                    "cjk-font",
                    IMAGE_CATEGORY,
                    "Japanese/CJK font",
                    CheckStatus::Ok,
                    format!("fontconfig families: {}", shown.join(", ")),
                    None,
                ));
            }
        }
        Err(_) => items.push(item(
            "cjk-font",
            IMAGE_CATEGORY,
            "Japanese/CJK font",
            CheckStatus::Warning,
            "fontconfig (`fc-list`) not found; Mima can only use fonts shipped with the game for image text rendering.",
            Some("Install fontconfig and a Japanese font such as Noto Sans CJK JP."),
        )),
    }
    match launcher::find_tool("fc-match") {
        Ok(path) => items.push(item(
            "fc-match",
            IMAGE_CATEGORY,
            "Font lookup (fc-match)",
            CheckStatus::Ok,
            format!("Found at {path}"),
            None,
        )),
        Err(_) => items.push(item(
            "fc-match",
            IMAGE_CATEGORY,
            "Font lookup (fc-match)",
            CheckStatus::Warning,
            "not found; system fonts cannot be resolved for image text Apply.",
            Some("Install fontconfig; games shipping their own fonts still work."),
        )),
    }
    items
}

fn check_config_writable() -> CheckItem {
    let Some(dir) = crate::config_dir() else {
        return item(
            "config-dir",
            STORAGE_CATEGORY,
            "Config folder",
            CheckStatus::Error,
            "Cannot determine the Mima config directory (HOME is not set).",
            Some("Check HOME and permissions for ~/.config/Mima."),
        );
    };
    check_dir_writable(&dir)
}

fn check_dir_writable(dir: &Path) -> CheckItem {
    if let Err(e) = std::fs::create_dir_all(dir) {
        return item(
            "config-dir",
            STORAGE_CATEGORY,
            "Config folder writable",
            CheckStatus::Error,
            format!("Cannot create {}: {e}", dir.display()),
            Some("Check folder permissions and disk space."),
        );
    }
    let probe = dir.join(format!(".system-check-{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            item(
                "config-dir",
                STORAGE_CATEGORY,
                "Config folder writable",
                CheckStatus::Ok,
                dir.display().to_string(),
                None,
            )
        }
        Err(e) => item(
            "config-dir",
            STORAGE_CATEGORY,
            "Config folder writable",
            CheckStatus::Error,
            format!("Cannot write inside {}: {e}", dir.display()),
            Some("Fix permissions on ~/.config/Mima or check disk space. Projects, caches and settings cannot be saved until this works."),
        ),
    }
}

fn endpoint_for_display(provider: &ProviderConfig) -> String {
    // Avoid touching network state; use the same resolved endpoint the
    // handler will contact where possible.
    provider.handler().endpoint
}

fn check_provider_connection(provider: &ProviderConfig) -> CheckItem {
    let label = provider.provider.label();
    let endpoint = endpoint_for_display(provider);
    match provider.health() {
        Ok(info) => item(
            "provider-connection",
            PROVIDER_CATEGORY,
            &format!("{label} connection"),
            CheckStatus::Ok,
            format!("{info} at {endpoint}"),
            None,
        ),
        Err(e) => item(
            "provider-connection",
            PROVIDER_CATEGORY,
            &format!("{label} connection"),
            CheckStatus::Error,
            format!("{label} at {endpoint}: {e}"),
            Some(match provider.provider {
                crate::provider::AiProvider::Ollama => {
                    "Start Ollama (`ollama serve`) or update the host/port in Settings → AI Engine."
                }
                crate::provider::AiProvider::OpenCode => {
                    "Start OpenCode (`opencode serve`) or check the server URL/password in Settings → AI Engine."
                }
                crate::provider::AiProvider::Claude => {
                    "Check the Claude API key and API base URL in Settings → AI Engine."
                }
            }),
        ),
    }
}

fn check_provider_model(provider: &ProviderConfig) -> CheckItem {
    let label = provider.provider.label();
    if provider.model.trim().is_empty() {
        item(
            "provider-model",
            PROVIDER_CATEGORY,
            "Selected model",
            CheckStatus::Error,
            format!("No {label} model selected."),
            Some("Choose a model in Settings → AI Engine. Use a vision-capable model for image OCR/translation."),
        )
    } else {
        item(
            "provider-model",
            PROVIDER_CATEGORY,
            "Selected model",
            CheckStatus::Ok,
            format!("{} · {}", provider.model, label),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_and_image_checks_cover_local_tools() {
        let mut items = check_launcher_tools();
        items.extend(check_image_tools());
        assert!(items.iter().any(|i| i.id == "bwrap"));
        assert!(items.iter().any(|i| i.id == "umu-run"));
        assert!(items.iter().any(|i| i.id == "proton"));
        assert!(items.iter().all(|i| !i.category.is_empty() && !i.detail.is_empty()));
        assert!(items.iter().any(|i| i.category == LAUNCHER_CATEGORY));
    }

    #[test]
    fn storage_check_detects_writable_and_uncreatable_dirs() {
        let dir = std::env::temp_dir().join(format!(
            "mima-syscheck-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let item = check_dir_writable(&dir);
        assert_eq!(item.status, CheckStatus::Ok);
        let _ = std::fs::remove_dir_all(&dir);

        let blocked = std::env::temp_dir().join(format!(
            "mima-syscheck-blocked-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&blocked, b"not a dir").unwrap();
        let bad = check_dir_writable(&blocked.join("child"));
        assert_eq!(bad.status, CheckStatus::Error);
        let _ = std::fs::remove_file(&blocked);
    }

    #[test]
    fn provider_model_check_flags_missing_model() {
        let cfg = ProviderConfig::claude("https://api.anthropic.com", "k", "");
        let item = check_provider_model(&cfg);
        assert_eq!(item.status, CheckStatus::Error);
        assert!(item.hint.is_some());
        let cfg = ProviderConfig::claude("https://api.anthropic.com", "k", "claude-sonnet-4-5");
        assert_eq!(check_provider_model(&cfg).status, CheckStatus::Ok);
    }
}
