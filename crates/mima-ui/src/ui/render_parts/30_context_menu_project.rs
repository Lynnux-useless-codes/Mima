impl AppState {
    fn append_menu_project_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        i: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        panel = panel.child(menu_item_with_icon(
            ("menu", 0),
            "assets/svgs/folder-open.svg@22",
            "Open project",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    if let Some(e) = state.projects.get(i) {
                        let p = e.path.clone();
                        if !project_root_available(&p) {
                            state.toast(
                                ToastKind::Error,
                                format!(
                                    "Project root folder isn't found or reachable: {p}"
                                ),
                                cx,
                            );
                        } else {
                            state.open_path(PathBuf::from(p), cx);
                        }
                    }
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item_with_icon(
            ("menu", 1),
            "assets/svgs/project-remove.svg@22",
            "Remove from dashboard",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.remove_project(i, false);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_item_with_icon(
            ("menu", 2),
            "assets/svgs/trash-bin.svg@22",
            "Delete project data",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.remove_project(i, true);
                    cx.notify();
                },
            ),
        ));
        panel
    }

    fn append_menu_save_key_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        key: String,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let knowledge = self.save_knowledge.get(&key).cloned();
        let has_note = knowledge
            .as_ref()
            .map(|k| !k.note.trim().is_empty())
            .unwrap_or(false);
        let explained = knowledge
            .as_ref()
            .and_then(|k| k.explained_at)
            .is_some();
        let job_busy = self.save_explain_job.is_some();
        let note_key = key.clone();
        panel = panel.child(menu_item(
            ("menu", 0),
            if has_note {
                "✎ Edit note…"
            } else {
                "✎ Add note…"
            },
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      w: &mut gpui::Window,
                      cx| {
                    state.menu = None;
                    state.open_save_note_edit(note_key.clone(), w, cx);
                },
            ),
        ));
        let explain_key = key.clone();
        panel = panel.child(menu_item(
            ("menu", 1),
            if explained {
                "♻ Re-explain key"
            } else {
                "✦ Explain key"
            },
            !job_busy,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.open_save_field_modal(
                        explain_key.clone(),
                        cx,
                    );
                    state.start_explain_key(
                        explain_key.clone(),
                        cx,
                    );
                },
            ),
        ));
        if explained || has_note {
            let view_key = key.clone();
            panel = panel.child(menu_item(
                ("menu", 2),
                "ⓘ View field info",
                true,
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        state.menu = None;
                        state.open_save_field_modal(
                            view_key.clone(),
                            cx,
                        );
                    },
                ),
            ));
        }
        panel = panel.child(menu_divider());
        let copy_key = key.clone();
        let copy_weak = cx.entity().downgrade();
        panel = panel.child(menu_item(
            ("menu", 3),
            "⧉ Copy key path",
            true,
            move |_ev: &gpui::ClickEvent,
                  _w: &mut gpui::Window,
                  cx: &mut App| {
                let _ = copy_weak.update(cx, |state: &mut AppState, _cx| {
                    state.menu = None;
                });
                cx.write_to_clipboard(
                    gpui::ClipboardItem::new_string(copy_key.clone()),
                );
            },
        ));
        panel
    }
}
