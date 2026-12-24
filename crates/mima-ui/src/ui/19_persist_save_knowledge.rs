impl AppState {
    fn persist_save_knowledge(&self) -> Result<(), String> {
        let path = saves_file().ok_or_else(|| "config folder unavailable".to_string())?;
        mima_core::save_save_knowledge(&path, &self.save_knowledge).map_err(|e| e.to_string())
    }

    fn open_save_field_modal(&mut self, key: String, cx: &mut gpui::Context<Self>) {
        let facts = self
            .save_loaded
            .as_ref()
            .and_then(|loaded| mima_core::save_field_facts(loaded, &key));
        self.save_fields_modal = None;
        self.save_field_modal = Some(SaveFieldModalState {
            key,
            facts,
            loading: false,
            error: None,
        });
        cx.notify();
    }

    fn open_save_fields_modal(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(loaded) = self.save_loaded.as_ref() else {
            return;
        };
        let rows = mima_core::all_save_field_facts(loaded)
            .into_iter()
            .map(|f| SaveFieldsModalRow {
                key: f.key,
                type_label: f.type_label,
                count: f.count,
            })
            .collect();
        self.save_field_modal = None;
        self.save_fields_modal = Some(SaveFieldsModalState {
            rows,
            scroll: gpui::UniformListScrollHandle::new(),
        });
        cx.notify();
    }

    fn open_save_note_edit(
        &mut self,
        key: String,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let existing = self
            .save_knowledge
            .get(&key)
            .map(|k| k.note.clone())
            .unwrap_or_default();
        let edit = LineEditState::at_end(&existing);
        let focus = cx.focus_handle();
        focus.focus(w);
        self.save_note_edit = Some(SaveNoteEditState {
            key,
            text: existing,
            edit,
            focus,
        });
        cx.notify();
    }

    fn commit_save_note_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.save_note_edit.take() else {
            return;
        };
        let note = draft.text.trim().to_string();
        let key = draft.key;
        let old_note = self
            .save_knowledge
            .get(&key)
            .map(|k| k.note.clone())
            .unwrap_or_default();
        if note != old_note {
            let explained = self
                .save_knowledge
                .get(&key)
                .and_then(|k| k.explained_at)
                .is_some();
            if note.is_empty() && !explained {
                self.save_knowledge.remove(&key);
            } else {
                let entry = self
                    .save_knowledge
                    .entry(key.clone())
                    .or_insert_with(|| mima_core::SaveFieldKnowledge {
                        key: key.clone(),
                        ..Default::default()
                    });
                entry.note = note;
                if explained {
                    entry.stale = true;
                }
                if entry.note.is_empty()
                    && entry.explained_at.is_none()
                    && entry.meanings.is_empty()
                    && entry.unclear_reason.is_empty()
                {
                    self.save_knowledge.remove(&key);
                }
            }
            if let Err(e) = self.persist_save_knowledge() {
                self.toast(
                    ToastKind::Error,
                    format!("Could not save saves.jsonl: {e}"),
                    cx,
                );
            } else {
                self.log(format!("Saved note for {key}"));
            }
        }
        cx.notify();
    }

    fn collect_pending_row_edits(
        &self,
    ) -> Result<Vec<(Vec<mima_core::SaveKey>, mima_core::SaveEdit)>, String> {
        let mut edits = Vec::new();
        for row in &self.save_rows {
            if !row.dirty {
                continue;
            }
            let edit = match row.entry.kind {
                mima_core::SaveKind::Bool => {
                    mima_core::SaveEdit::Bool(row.bool_value)
                }
                kind => mima_core::parse_save_edit(kind, &row.text)
                    .map_err(|e| format!("{}: {e}", row.entry.display))?,
            };
            edits.push((row.entry.path.clone(), edit));
        }
        Ok(edits)
    }

    fn rebuild_save_rows_after_tree_change(&mut self, cx: &mut gpui::Context<Self>) {
        let rows = {
            let Some(loaded) = self.save_loaded.as_mut() else {
                return;
            };
            loaded.entries =
                mima_core::flatten_save_for_format(&loaded.root, &loaded.format);
            let mut rows = Vec::with_capacity(loaded.entries.len());
            for entry in &loaded.entries {
                let text = mima_core::save_entry_text(&loaded.root, entry);
                rows.push(SaveRowState {
                    entry: entry.clone(),
                    edit: LineEditState::at_end(&text),
                    text,
                    bool_value: mima_core::save_entry_bool(&loaded.root, entry)
                        .unwrap_or(false),
                    dirty: false,
                    focus: cx.focus_handle(),
                });
            }
            rows
        };
        self.save_rows = rows;
        self.save_scroll = gpui::UniformListScrollHandle::new();
        self.save_tree_dirty = true;
        cx.notify();
    }

    fn insert_structural_value(
        &mut self,
        path: Vec<mima_core::SaveKey>,
        value: Value,
        cx: &mut gpui::Context<Self>,
    ) -> Result<(), String> {
        let edits = self.collect_pending_row_edits()?;
        {
            let loaded = self
                .save_loaded
                .as_mut()
                .ok_or_else(|| "No save loaded".to_string())?;
            let mut working = loaded.root.clone();
            if !edits.is_empty() {
                mima_core::apply_save_edits(&mut working, &edits)?;
            }
            mima_core::insert_save_value(&mut working, &path, value)?;
            loaded.root = working;
        }
        self.rebuild_save_rows_after_tree_change(cx);
        Ok(())
    }

    fn restore_recent_save_folder(&mut self, cx: &mut gpui::Context<Self>) {
        if self.save_tree.is_some() {
            return;
        }
        let folders = self.save_history.recent_folders.clone();
        for folder in folders {
            let path = PathBuf::from(&folder);
            if path.is_dir() {
                self.start_save_tree_scan(path, cx);
                break;
            }
        }
    }

    fn open_recent_save_folder(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        let dir = PathBuf::from(&path);
        if !dir.is_dir() {
            self.toast(
                ToastKind::Error,
                format!("Folder not found: {path}"),
                cx,
            );
            return;
        }
        self.start_save_tree_scan(dir, cx);
        cx.notify();
    }

    fn clear_save_history(&mut self, cx: &mut gpui::Context<Self>) {
        self.save_history = SaveHistory::default();
        save_save_history(&self.save_history);
        cx.notify();
    }

    fn open_save_add_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let data = {
            let Some(loaded) = self.save_loaded.as_ref() else {
                return;
            };
            let Some(scope_val) =
                mima_core::save_value_at(&loaded.root, &self.save_scope)
            else {
                return;
            };
            match scope_val {
                Value::Array(items) => {
                    (true, infer_array_item_template(items), Vec::new())
                }
                Value::Object(current_map) => {
                    let suggestions = infer_object_field_suggestions(
                        &loaded.root,
                        &self.save_scope,
                        current_map,
                    );
                    (false, None, suggestions)
                }
                _ => return,
            }
        };
        let focus = cx.focus_handle();
        if !data.0 {
            focus.focus(w);
        }
        self.save_add_modal = Some(SaveAddModalState {
            scope: self.save_scope.clone(),
            is_array: data.0,
            template: data.1,
            suggestions: data.2,
            field_key: String::new(),
            field_key_edit: LineEditState::default(),
            field_key_focus: focus,
            selected_kind: SaveAddType::Text,
            error: None,
        });
        cx.notify();
    }

    fn confirm_add_array_item(&mut self, cx: &mut gpui::Context<Self>) {
        let (scope, value) = {
            let Some(modal) = self.save_add_modal.as_ref() else {
                return;
            };
            let value = match &modal.template {
                Some(t) => t.value.clone(),
                None => modal.selected_kind.default_value(),
            };
            (modal.scope.clone(), value)
        };
        let Some(Value::Array(items)) = self
            .save_loaded
            .as_ref()
            .and_then(|l| mima_core::save_value_at(&l.root, &scope))
        else {
            if let Some(modal) = self.save_add_modal.as_mut() {
                modal.error = Some("This container is no longer an array".into());
            }
            cx.notify();
            return;
        };
        let len = items.len();
        let mut path = scope;
        path.push(mima_core::SaveKey::Index(len));
        let new_scope = path.clone();
        let enters_container = value.is_object() || value.is_array();
        match self.insert_structural_value(path, value, cx) {
            Ok(()) => {
                if enters_container {
                    self.save_scope = new_scope;
                } else {
                    let last_row = self
                        .save_loaded
                        .as_ref()
                        .map(|loaded| {
                            build_save_scope_view(
                                &loaded.root,
                                &self.save_rows,
                                &self.save_scope,
                                &loaded.format,
                            )
                            .rows
                            .len()
                        })
                        .unwrap_or(0);
                    if last_row > 0 {
                        self.save_scroll.scroll_to_item(
                            last_row - 1,
                            gpui::ScrollStrategy::Bottom,
                        );
                    }
                }
                self.save_add_modal = None;
                self.toast(
                    ToastKind::Info,
                    if enters_container {
                        "Added array item — edit its fields, then Save changes"
                    } else {
                        "Added array item — edit its value, then Save changes"
                    },
                    cx,
                );
                cx.notify();
            }
            Err(e) => {
                if let Some(modal) = self.save_add_modal.as_mut() {
                    modal.error = Some(e.clone());
                }
                self.toast(ToastKind::Error, e, cx);
                cx.notify();
            }
        }
    }

}
