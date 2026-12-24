impl AppState {
    /// Restore one applied file (e.g. a plugin script) from its backup.
    fn undo_applied_file(&mut self, file: String, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before restoring files",
                cx,
            );
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            return;
        };

        let display = file
            .strip_prefix("root:")
            .unwrap_or(file.as_str())
            .to_string();
        self.log(format!("Restoring {display}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let file_for_task = file.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_file_rpgm(&root, &backup_dir, &file_for_task)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(report) => {
                            state.translations_applied = state
                                .current_project_id()
                                .and_then(|id| state.backup_dir(&id))
                                .map(|dir| mima_core::is_applied(&dir))
                                .unwrap_or(false);
                            // Keep the cache newer than the restored file so
                            // the next launch reuses the saved translations.
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored {} ({} file(s) still applied)",
                                report.file, report.remaining
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Restored {display} — {} file(s) still applied",
                                    report.remaining
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                if report.file == format!("root:{rel}") {
                                    state.reload_image_preview(rel, cx);
                                }
                            }
                        }
                        Err(e) => {
                            state.log(format!("Restore failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Restore failed: {e}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Diagnostic mode: cycle through every file section once per second.
    fn sim_files(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut round = 0usize;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    let files: Vec<String> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let mut f: Vec<String> = state.groups.keys().cloned().collect();
                            f.sort();
                            f
                        })
                        .unwrap_or_default();
                    if files.is_empty() {
                        continue;
                    }
                    let file = files[round % files.len()].clone();
                    round += 1;
                    eprintln!("[mima] SIM select {file}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.selected_file = Some(file.clone());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: show one string at a time, logging it first.
    fn sim_strings(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let group = std::env::var("MIMA_SIM_GROUP").unwrap_or_default();
                let mut step = 0usize;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(300))
                        .await;
                    let pair: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let idxs: Vec<usize> = if group.is_empty() {
                                (0..table.strings.len()).collect()
                            } else {
                                (0..table.strings.len())
                                    .filter(|&j| table.strings[j].key.contains(&group))
                                    .collect()
                            };
                            if idxs.is_empty() {
                                return None;
                            }
                            let j = idxs[step % idxs.len()];
                            Some((
                                j,
                                table.strings[j]
                                    .source
                                    .chars()
                                    .take(70)
                                    .collect::<String>(),
                            ))
                        })
                        .ok()
                        .flatten();
                    let Some((j, snippet)) = pair else {
                        step += 1;
                        continue;
                    };
                    eprintln!("[mima] SIM string {j}: {snippet:?}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.sim_rows = Some(vec![j]);
                        cx.notify();
                    });
                    step += 1;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: open the editor on a Map002 string and commit it.
    fn sim_edit(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let found: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let idx = table
                                .strings
                                .iter()
                                .position(|s| s.key.contains("Map002"))?;
                            Some((
                                idx,
                                table.strings[idx].translation.clone().unwrap_or_default(),
                            ))
                        })
                        .ok()
                        .flatten();
                    let Some((idx, current)) = found else { continue };
                    let group = this
                        .read_with(&cx, |state: &AppState, _| {
                            state
                                .groups
                                .iter()
                                .find(|(_, v)| v.contains(&idx))
                                .map(|(k, _)| k.clone())
                        })
                        .ok()
                        .flatten();
                    eprintln!("[mima] SIM edit {idx} current={current:?}");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        if let Some(g) = group {
                            state.selected_file = Some(g);
                        }
                        state.editing = Some(EditState::new(
                            idx,
                            format!("{current}[edited]"),
                            0,
                        ));
                        if std::env::var("MIMA_SIM_SELECT").is_ok() {
                            if let Some(e) = state.editing.as_mut() {
                                e.anchor = Some(2);
                                e.cursor =
                                    20.min(e.buffer.chars().count());
                            }
                        }
                        cx.notify();
                    });
                    if std::env::var("MIMA_SIM_EDIT_HOLD").is_ok() {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(3600))
                            .await;
                    } else {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(8))
                            .await;
                    }
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.commit_edit(cx);
                        cx.notify();
                    });
                    let saved: Option<String> = this
                        .read_with(&cx, |state: &AppState, _| {
                            state
                                .table
                                .as_ref()
                                .and_then(|t| t.strings.get(idx))
                                .and_then(|s| s.translation.clone())
                        })
                        .ok()
                        .flatten();
                    eprintln!("[mima] SIM edit saved={saved:?}");
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: show string/file context menus alternately.
    fn sim_menu(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut toggle = false;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let info: Option<(usize, String)> = this
                        .read_with(&cx, |state: &AppState, _| {
                            let table = state.table.as_ref()?;
                            let file = state.selected_file.clone()?;
                            let idx = *state.groups.get(&file)?.first()?;
                            let _ = table;
                            Some((idx, file))
                        })
                        .ok()
                        .flatten();
                    if let Some((idx, file)) = info {
                        let target = if toggle {
                            MenuTarget::File(file)
                        } else {
                            MenuTarget::String(idx)
                        };
                        toggle = !toggle;
                        eprintln!("[mima] SIM menu {target:?}");
                        let _ = this.update(&mut cx, |state: &mut Self, cx| {
                            state.menu = Some(ContextMenuState {
                                target,
                                x: 600.0,
                                y: 260.0,
                                submenu_open: false,
                            });
                            cx.notify();
                        });
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(7))
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.menu = None;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Diagnostic mode: translate the selected file once after loading.
    fn sim_translate(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(4))
                    .await;
                let single = std::env::var("MIMA_SIM_TRANSLATE_ONE").is_ok();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if single {
                        let idx = state.table.as_ref().and_then(|t| {
                            t.strings.iter().position(|s| {
                                s.translation.as_deref().unwrap_or("").is_empty()
                                    && !s.source.trim().is_empty()
                            })
                        });
                        if let Some(idx) = idx {
                            eprintln!("[mima] SIM translate one {idx}");
                            state.translate_indices(vec![idx], "single".into(), cx);
                        }
                    } else if state.table.is_some() {
                        state.translate_section(cx);
                    }
                    cx.notify();
                });

                // Diagnostic: cancel after N seconds (MIMA_SIM_CANCEL_AFTER).
                if let Some(secs) = std::env::var("MIMA_SIM_CANCEL_AFTER")
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(secs))
                        .await;
                    eprintln!("[mima] SIM cancel after {secs}s");
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        if let Some(c) = &state.ai_control {
                            c.cancel();
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

}
