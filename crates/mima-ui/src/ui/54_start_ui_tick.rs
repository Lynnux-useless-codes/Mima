impl AppState {
    /// Repaint once per second while translating so elapsed/ETA stay live.
    /// Also notice strings written by the embedded MCP server.
    fn start_ui_tick(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.poll_cheat_game_process(cx);
                        // Pick up projects created by the embedded MCP server
                        // (or another Mima instance) without a restart.
                        let projects_mtime = projects_file()
                            .and_then(|f| {
                                std::fs::metadata(f).and_then(|m| m.modified()).ok()
                            });
                        if projects_mtime != state.projects_mtime {
                            state.projects_mtime = projects_mtime;
                            let disk = load_projects();
                            if !disk.is_empty() {
                                state.projects = disk;
                                cx.notify();
                            }
                        }
                        let activity: Vec<bool> = state
                            .projects
                            .iter()
                            .map(|entry| state.project_translation_running(entry))
                            .collect();
                        if state.project_activity != activity {
                            state.project_activity = activity;
                            cx.notify();
                        }
                        // Track MCP-started translation jobs so the editor
                        // header can show live progress and a cancel button.
                        let external = state.external_translation_running();
                        let had_external = state.mcp_external_running;
                        state.mcp_external_running = external;
                        let current_id = state.current_project_id();
                        let job = if state.ai_running {
                            None
                        } else {
                            mima_mcp::jobs::status(None)
                                .ok()
                                .and_then(|v| McpJobView::from_status(&v))
                                .filter(|j| Some(&j.project_id) == current_id.as_ref())
                        };
                        let had_job = state.mcp_job.is_some();
                        state.mcp_job = job;
                        if external || had_external || state.mcp_job.is_some() || had_job {
                            cx.notify();
                        }
                        if state.ai_running {
                            cx.notify();
                            return;
                        }
                        if state.editing.is_some() {
                            return;
                        }
                        let Some(id) = state.current_project_id() else {
                            return;
                        };
                        let Some(cache) = state.cache_path(&id) else {
                            return;
                        };
                        let mtime = std::fs::metadata(&cache)
                            .and_then(|m| m.modified())
                            .ok();
                        if state.cache_mtime.is_none() {
                            state.cache_mtime = mtime;
                            return;
                        }
                        if mima_core::translation_lock_active(&cache) {
                            return;
                        }
                        if mtime.is_some() && mtime != state.cache_mtime {
                            state.reload_cached_table(cx);
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn finish_translation(&mut self, err: Option<anyhow::Error>, cx: &mut gpui::Context<Self>) {
        let cancelled = self
            .ai_control
            .as_ref()
            .map(|c| c.is_cancelled())
            .unwrap_or(false);
        self.ai_running = false;
        self.ai_paused = false;
        self.ai_control = None;
        self.translation_lock = None;
        self.ai_started = None;
        self.ai_finish_at = None;
        self.ai_paused_at = None;
        self.ai_paused_total = std::time::Duration::ZERO;
        let done = self.ai_done;
        let total = self.ai_total;
        let missing = total.saturating_sub(done);
        self.log(format!("AI: translated {done}/{total} strings"));
        self.record_project();
        self.save_project_cache();
        if !self.search_query.is_empty() {
            self.run_search();
        }
        if self.project_running {
            let file_name = self
                .selected_file
                .clone()
                .map(|f| {
                    f.strip_suffix(".json")
                        .unwrap_or(f.as_str())
                        .to_string()
                })
                .unwrap_or_else(|| "File".into());
            if cancelled {
                self.project_running = false;
                self.project_queue.clear();
                self.toast(ToastKind::Info, "Project translation cancelled", cx);
            } else {
                if let Some(e) = &err {
                    self.toast(ToastKind::Error, format!("{file_name}: {e}"), cx);
                }
                let msg = if missing > 0 {
                    format!("{file_name} translated {done}/{total} — {missing} failed")
                } else {
                    format!("{file_name} translated {done}/{total}")
                };
                self.toast(ToastKind::Info, msg, cx);
                self.translate_next_file(cx);
            }
        } else if cancelled {
            self.toast(
                ToastKind::Info,
                format!("Translation cancelled — {done}/{total} saved"),
                cx,
            );
        } else if let Some(e) = err {
            if let Some(unreach) = e.downcast_ref::<ProviderUnreachable>() {
                self.ollama_ok = Some(false);
                let msg = match unreach.provider {
                    AiProvider::Ollama => {
                        "Ollama stopped responding — start it with `ollama serve`, then try again"
                    }
                    AiProvider::OpenCode => {
                        "OpenCode stopped responding — start it with `opencode serve`, then try again"
                    }
                    AiProvider::Claude => {
                        "Claude stopped responding — check the network and API base URL/API key, then try again"
                    }
                };
                self.toast(ToastKind::Error, msg, cx);
            } else {
                self.toast(ToastKind::Error, format!("Translation failed: {e}"), cx);
            }
        } else if done == 0 && total > 0 {
            let msg = if let Some(err) = &self.ai_last_error {
                format!("Translation failed: {err}")
            } else {
                "Translation produced no usable result — check the model and log".into()
            };
            self.toast(ToastKind::Error, msg, cx);
        } else if missing > 0 {
            self.toast(
                ToastKind::Info,
                format!("Translated {done} of {total} ({missing} failed — run again to retry)"),
                cx,
            );
        }
        if !self.ai_denied.is_empty() {
            let count = self.ai_denied.len();
            let previews: Vec<String> = self.ai_denied.iter().take(3).cloned().collect();
            let more = if count > previews.len() {
                format!(" (+{} more)", count - previews.len())
            } else {
                String::new()
            };
            self.toast(
                ToastKind::Error,
                format!(
                    "Provider denied {} string{}: \"{}\"{} — other strings translated",
                    count,
                    if count == 1 { "" } else { "s" },
                    previews.join("\", \""),
                    more
                ),
                cx,
            );
        }
        if self.settings.provider == AiProvider::OpenCode {
            self.fetch_usage(cx);
        }
        cx.notify();
    }

    fn visible_strings(&self) -> Vec<usize> {
        if !self.search_hits.is_empty() {
            if let Some(file) = &self.selected_file {
                if let Some((_, indices)) = self
                    .search_hits
                    .iter()
                    .find(|(name, _)| name == file)
                {
                    return indices.clone();
                }
            }
            return self
                .search_hits
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .collect();
        }
        if let (Some(table), Some(file)) = (&self.table, &self.selected_file) {
            if let Some(indices) = self.groups.get(file) {
                return indices.clone();
            }
            return (0..table.strings.len()).collect();
        }
        Vec::new()
    }
}
fn config_dir() -> Option<PathBuf> {
    let dir = mima_core::config_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn projects_file() -> Option<PathBuf> {
    Some(config_dir()?.join("projects.json"))
}

fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.json"))
}

fn saves_file() -> Option<PathBuf> {
    Some(config_dir()?.join("saves.jsonl"))
}

fn save_history_file() -> Option<PathBuf> {
    Some(config_dir()?.join("save_history.json"))
}

const MAX_HISTORY_FILES: usize = 12;
const MAX_HISTORY_FOLDERS: usize = 8;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct SaveHistory {
    #[serde(default)]
    recent_files: Vec<String>,
    #[serde(default)]
    recent_folders: Vec<String>,
}

impl SaveHistory {
    fn record_file(&mut self, path: &str) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_string());
        self.recent_files.truncate(MAX_HISTORY_FILES);
    }

    fn record_folder(&mut self, path: &str) {
        self.recent_folders.retain(|p| p != path);
        self.recent_folders.insert(0, path.to_string());
        self.recent_folders.truncate(MAX_HISTORY_FOLDERS);
    }
}

fn normalize_history_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

fn load_save_history() -> SaveHistory {
    let Some(file) = save_history_file() else {
        return SaveHistory::default();
    };
    let mut history: SaveHistory = std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    history.recent_files.retain(|p| !p.trim().is_empty());
    history.recent_folders.retain(|p| !p.trim().is_empty());
    history
}

fn save_save_history(history: &SaveHistory) {
    let Some(file) = save_history_file() else {
        return;
    };
    if let Ok(json) = serde_json::to_string_pretty(history) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

/// One game folder remembered by the Cheats tab.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct CheatGameEntry {
    path: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    engine: String,
    /// Relative path of the chosen launcher inside the game folder.
    #[serde(default)]
    executable: Option<String>,
    /// LANG/LC_ALL override such as `ja_JP.UTF-8`; None = system locale.
    #[serde(default)]
    locale: Option<String>,
    /// Keep network access in the bubblewrap sandbox (`--online`).
    #[serde(default)]
    online: bool,
    /// Launch outside bubblewrap (`--I-LIKE-IT-RAW` equivalent).
    #[serde(default)]
    raw: bool,
    // Bubblewrap sandbox options (defaults match env.sh).
    #[serde(default)]
    bw_writable_home: bool,
    #[serde(default)]
    bw_share_tmp: bool,
    #[serde(default = "cheat_default_true")]
    bw_x11: bool,
    #[serde(default = "cheat_default_true")]
    bw_runtime: bool,
    #[serde(default = "cheat_default_true")]
    bw_unshare_pid: bool,
    #[serde(default = "cheat_default_true")]
    bw_new_session: bool,
    #[serde(default = "cheat_default_true")]
    bw_die_with_parent: bool,
    #[serde(default)]
    bw_unshare_ipc: bool,
    #[serde(default)]
    bw_unshare_uts: bool,
    /// Use a separate Wine/Proton prefix for this game instead of the app default.
    #[serde(default)]
    use_own_prefix: bool,
    /// Pinned to the top of the Cheats game history.
    #[serde(default)]
    favorite: bool,
}

fn cheat_default_true() -> bool {
    true
}

