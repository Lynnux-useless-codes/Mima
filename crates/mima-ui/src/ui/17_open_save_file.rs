impl AppState {
    /// Save Editor: pick a save file directly, parse it, and build rows.
    fn open_save_file(&mut self, cx: &mut gpui::Context<Self>) {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Open save file")
            .add_filter(
                "Save files (JSON, SAV, .NET, ES3, KSD, KDT, RPGSAVE, SAVE, OpenBOR)",
                &[
                    "json", "sav", "es3", "txt", "ksd", "kdt", "rpgsave", "save",
                    "s00", "s01", "s02", "s03", "s04", "s05", "s06", "s07", "s08",
                    "s09", "hi", "cfg",
                ],
            )
            .add_filter("JSON / SAV saves (incl. Unity .NET)", &["json", "sav"])
            .add_filter("Unity .NET BinaryFormatter saves (SAV)", &["sav"])
            .add_filter("Easy Save 3 saves (ES3, TXT)", &["es3", "txt"])
            .add_filter("KiriKiri saves (KSD, KDT)", &["ksd", "kdt"])
            .add_filter("RPG Maker MV saves (RPGSAVE)", &["rpgsave"])
            .add_filter("Ren'Py saves (SAVE)", &["save"])
            .add_filter(
                "OpenBOR saves (SAV, S00+, HI, CFG)",
                &[
                    "sav", "s00", "s01", "s02", "s03", "s04", "s05", "s06",
                    "s07", "s08", "s09", "hi", "cfg",
                ],
            );
        let default_dir = self
            .save_browser
            .as_ref()
            .and_then(|b| b.root.as_deref())
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| {
                self.save_path
                    .as_ref()
                    .and_then(|p| std::path::Path::new(p).parent())
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_path_buf())
            })
            .or_else(|| {
                std::path::Path::new(DEFAULT_SAVE_PATH)
                    .parent()
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_path_buf())
            });
        if let Some(dir) = default_dir {
            dialog = dialog.set_directory(dir);
        }
        let dialog = dialog.pick_file();

        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(file) = dialog.await else { return };
                let path = file.path().to_path_buf();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.request_load_save(path.to_string_lossy().into_owned(), cx);
                });
            }
        })
        .detach();
    }

    /// Save Editor: validate row buffers, apply them to the loaded save, and
    /// write back to the same file (keeping a `.bak` of the previous file).
    fn save_save_edits(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(path_str) = self.save_path.clone() else {
            return;
        };
        let Some(mut loaded) = self.save_loaded.clone() else {
            return;
        };
        let mut edits: Vec<(Vec<mima_core::SaveKey>, mima_core::SaveEdit)> = Vec::new();
        let mut validation_error: Option<String> = None;
        for row in &self.save_rows {
            let edit = match row.entry.kind {
                mima_core::SaveKind::Bool => mima_core::SaveEdit::Bool(row.bool_value),
                kind => match mima_core::parse_save_edit(kind, &row.text) {
                    Ok(edit) => edit,
                    Err(e) => {
                        validation_error = Some(format!("{}: {e}", row.entry.display));
                        break;
                    }
                },
            };
            if row.dirty {
                edits.push((row.entry.path.clone(), edit));
            }
        }
        if let Some(e) = validation_error {
            self.toast(ToastKind::Error, e, cx);
            return;
        }
        if edits.is_empty() && !self.save_tree_dirty {
            self.toast(ToastKind::Info, "No changes to save", cx);
            return;
        }
        if let Err(e) = mima_core::apply_save_edits(&mut loaded.root, &edits) {
            self.toast(ToastKind::Error, format!("Save failed: {e}"), cx);
            return;
        }
        if let Err(e) = mima_core::write_loaded_save_file(
            std::path::Path::new(&path_str),
            &loaded.root,
            &loaded.style,
            &loaded.format,
        ) {
            self.toast(ToastKind::Error, format!("Save failed: {e}"), cx);
            return;
        }
        for row in &mut self.save_rows {
            let text = mima_core::save_entry_text(&loaded.root, &row.entry);
            row.edit.reset(&text);
            row.text = text;
            if let Some(b) = mima_core::save_entry_bool(&loaded.root, &row.entry) {
                row.bool_value = b;
            }
            row.dirty = false;
        }
        self.save_loaded = Some(loaded);
        self.save_tree_dirty = false;
        self.log(format!("Saved {path_str} (previous file kept as .bak)"));
        self.toast(ToastKind::Info, "Save written", cx);
        cx.notify();
    }

}
