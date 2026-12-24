impl AppState {
    fn append_menu_file_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        file: String,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let file = file.clone();
        let (done, total) = self
            .groups
            .get(&file)
            .map(|v| {
                let done = self
                    .table
                    .as_ref()
                    .map(|t| {
                        v.iter()
                            .filter(|&&i| {
                                !t.strings[i]
                                    .translation
                                    .as_deref()
                                    .unwrap_or("")
                                    .is_empty()
                            })
                            .count()
                    })
                    .unwrap_or(0);
                (done, v.len())
            })
            .unwrap_or((0, 0));

        panel = panel.child(menu_item(
            ("menu", 0),
            "⚡ Translate file",
            done < total,
            {
                let file = file.clone();
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        state.menu = None;
                        state.selected_file = Some(file.clone());
                        state.translate_section(cx);
                        cx.notify();
                    },
                )
            },
        ));
        panel = panel.child(menu_item(
            ("menu", 6),
            "♻ Retranslate whole file",
            total > 0,
            {
                let file = file.clone();
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        state.menu = None;
                        state.selected_file = Some(file.clone());
                        state.retranslate_file(cx);
                        cx.notify();
                    },
                )
            },
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", 2),
            "🗑 Discard translations in file",
            done > 0,
            {
                let file = file.clone();
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        state.menu = None;
                        state.discard_file_translations(&file);
                        cx.notify();
                    },
                )
            },
        ));
        panel
    }

    fn append_menu_translate_button_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        panel = panel.child(menu_item(
            ("menu", 2),
            "⤓ Translate whole project",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.translate_project(cx);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", 0),
            "⚡ Translate untranslated",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.translate_section(cx);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_item(
            ("menu", 1),
            "♻ Retranslate whole file",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.retranslate_file(cx);
                    cx.notify();
                },
            ),
        ));
        panel
    }
}
