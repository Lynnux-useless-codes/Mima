//! Local dependency and capability checks for Settings → System Check and
//! the Cheats launch panel. Checks only read local files / invoke `--version`
//! or tiny probes; the selected AI provider gets one health request.

use crate::launcher;
use crate::provider::ProviderConfig;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub id: String,
    pub category: String,
    pub label: String,
    pub status: CheckStatus,
    pub detail: String,
    pub hint: Option<String>,
}

impl CheckItem {
    pub fn is_ok(&self) -> bool {
        self.status == CheckStatus::Ok
    }
}

/// Fast check used to enable/disable sandbox controls before the full
/// System Check page has run. Only looks for the `bwrap` executable.
pub fn bubblewrap_installed() -> bool {
    launcher::find_tool("bwrap").is_ok()
}

/// Run every local check plus one health check for the selected AI provider.
pub fn run_all_checks(provider: &ProviderConfig) -> Vec<CheckItem> {
    let mut items = run_local_checks();
    items.push(check_provider_connection(provider));
    items.push(check_provider_model(provider));
    items
}

/// Local checks without any network request.
pub fn run_local_checks() -> Vec<CheckItem> {
    let mut items = Vec::new();
    items.extend(check_launcher_tools());
    items.extend(check_image_tools());
    items.push(check_config_writable());
    items
}

fn item(
    id: &str,
    category: &str,
    label: &str,
    status: CheckStatus,
    detail: impl Into<String>,
    hint: Option<&str>,
) -> CheckItem {
    CheckItem {
        id: id.into(),
        category: category.into(),
        label: label.into(),
        status,
        detail: detail.into(),
        hint: hint.map(str::to_string),
    }
}

const LAUNCHER_CATEGORY: &str = "Cheats & Launcher";
const PROVIDER_CATEGORY: &str = "AI Provider";
const IMAGE_CATEGORY: &str = "Images & Fonts";
const STORAGE_CATEGORY: &str = "Storage";

fn check_launcher_tools() -> Vec<CheckItem> {
    let mut items = vec![check_bubblewrap()];

    match launcher::find_tool("umu-run") {
        Ok(path) => items.push(item(
            "umu-run",
            LAUNCHER_CATEGORY,
            "umu-run (Wine/Proton launcher)",
            CheckStatus::Ok,
            format!("Found at {path}"),
            None,
        )),
        Err(e) => items.push(item(
            "umu-run",
            LAUNCHER_CATEGORY,
            "umu-run (Wine/Proton launcher)",
            CheckStatus::Warning,
            format!("{e}. `.exe` games cannot launch from the Cheats tab."),
            Some("Install umu-launcher / umu-run. Native, .sh and .py launchers still work without it."),
        )),
    }

    match launcher::resolve_proton_dir() {
        Ok(path) if path.is_dir() => items.push(item(
            "proton",
            LAUNCHER_CATEGORY,
            "Proton runtime",
            CheckStatus::Ok,
            format!("Using {}", path.display()),
            None,
        )),
        Ok(path) => items.push(item(
            "proton",
            LAUNCHER_CATEGORY,
            "Proton runtime",
            CheckStatus::Warning,
            format!("Not found at {}", path.display()),
            Some("Install GE-Proton there or set PROTONPATH to a Proton folder before launching .exe games."),
        )),
        Err(e) => items.push(item(
            "proton",
            LAUNCHER_CATEGORY,
            "Proton runtime",
            CheckStatus::Warning,
            e,
            Some("Install GE-Proton and set PROTONPATH for .exe games."),
        )),
    }

    match launcher::find_tool("sh").or_else(|_| {
        if Path::new("/bin/sh").is_file() {
            Ok("/bin/sh".into())
        } else {
            Err("`sh` was not found".to_string())
        }
    }) {
        Ok(path) => items.push(item(
            "sh",
            LAUNCHER_CATEGORY,
            "Shell launcher (.sh)",
            CheckStatus::Ok,
            format!("Found at {path}"),
            None,
        )),
        Err(e) => items.push(item(
            "sh",
            LAUNCHER_CATEGORY,
            "Shell launcher (.sh)",
            CheckStatus::Warning,
            e,
            Some("Install a POSIX shell; `.sh` launch scripts cannot start without it."),
        )),
    }

    match launcher::find_tool("python3") {
        Ok(path) => items.push(item(
            "python3",
            LAUNCHER_CATEGORY,
            "Python launcher (.py)",
            CheckStatus::Ok,
            format!("Found at {path}"),
            None,
        )),
        Err(e) => items.push(item(
            "python3",
            LAUNCHER_CATEGORY,
            "Python launcher (.py)",
            CheckStatus::Warning,
            format!("{e}. `.py` launch scripts cannot start."),
            Some("Install Python 3 if the game uses a .py launcher."),
        )),
    }

    match launcher::find_tool("hyprctl") {
        Ok(path) => items.push(item(
            "hyprctl",
            LAUNCHER_CATEGORY,
            "Hyprland window detection",
            CheckStatus::Ok,
            format!("Found at {path}"),
            None,
        )),
        Err(_) => items.push(item(
            "hyprctl",
            LAUNCHER_CATEGORY,
            "Hyprland window detection",
            CheckStatus::Ok,
            "Optional: hyprctl not found. Game launch still works; window detection is unavailable outside Hyprland.",
            None,
        )),
    }

    items
}

fn run_probe(program: &str, args: &[&str], timeout_ms: u64) -> Result<std::process::ExitStatus, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if started.elapsed() > Duration::from_millis(timeout_ms) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("timed out after {}s", timeout_ms / 1000));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn check_bubblewrap() -> CheckItem {
    let path = match launcher::find_tool("bwrap") {
        Ok(path) => path,
        Err(_) => {
            return item(
                "bwrap",
                LAUNCHER_CATEGORY,
                "Bubblewrap (offline/sandbox launch)",
                CheckStatus::Error,
                "Bubblewrap not found in PATH or standard profile locations.",
                Some("Install bubblewrap (`bubblewrap`; NixOS: add `pkgs.bubblewrap`). Offline/sandbox Cheats launches are disabled until then; switch Mode to Raw to launch without sandbox."),
            );
        }
    };
    let version = Command::new(&path)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown version".into());
    let sh = launcher::find_tool("sh").or_else(|_| {
        if Path::new("/bin/sh").is_file() {
            Ok("/bin/sh".into())
        } else {
            Err("sh not found".to_string())
        }
    });
    let Ok(sh) = sh else {
        return item(
            "bwrap",
            LAUNCHER_CATEGORY,
            "Bubblewrap (offline/sandbox launch)",
            CheckStatus::Warning,
            format!("{version} at {path}, but `sh` is missing so the sandbox probe could not run."),
            Some("Install a POSIX shell; this looks unusual — check your PATH."),
        );
    };
    let args = [
        "--die-with-parent",
        "--unshare-pid",
        "--new-session",
        "--ro-bind",
        "/",
        "/",
        "--dev-bind",
        "/dev",
        "/dev",
        "--proc",
        "/proc",
        "--tmpfs",
        "/tmp",
        "--unshare-net",
        "--",
        &sh,
        "-c",
        "exit 0",
    ];
    match run_probe(&path, &args, 4000) {
        Ok(status) if status.success() => item(
            "bwrap",
            LAUNCHER_CATEGORY,
            "Bubblewrap (offline/sandbox launch)",
            CheckStatus::Ok,
            format!("{version} at {path} · offline sandbox probe passed"),
            None,
        ),
        Ok(status) => item(
            "bwrap",
            LAUNCHER_CATEGORY,
            "Bubblewrap (offline/sandbox launch)",
            CheckStatus::Error,
            format!("{version} at {path} · offline sandbox probe failed ({status})."),
            Some("Bubblewrap is installed but cannot create a sandbox here (check user namespaces/AppArmor). Offline/sandbox launch is disabled; use Raw mode until fixed."),
        ),
        Err(e) => item(
            "bwrap",
            LAUNCHER_CATEGORY,
            "Bubblewrap (offline/sandbox launch)",
            CheckStatus::Error,
            format!("{version} at {path} · offline sandbox probe failed: {e}"),
            Some("Bubblewrap is installed but cannot create a sandbox here (check user namespaces/AppArmor). Offline/sandbox launch is disabled; use Raw mode until fixed."),
        ),
    }
}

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
