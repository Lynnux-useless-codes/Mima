impl AppState {
    fn append_menu_image_area_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        rel: String,
        include: bool,
        index: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if include {
            let rel_translate = rel.clone();
            let busy = self.image_text_loading.contains(&rel)
                || self.image_translate_loading.contains(&rel);
            panel = panel.child(menu_item(
                ("menu", 0),
                "⚡ Translate checked area",
                !busy,
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        state.menu = None;
                        state.translate_image_mask_area(
                            rel_translate.clone(),
                            index,
                            cx,
                        );
                        cx.notify();
                    },
                ),
            ));
            panel = panel.child(menu_divider());
        }
        let rename_id = if include { 1 } else { 0 };
        let delete_id = if include { 2 } else { 1 };
        let rel_rename = rel.clone();
        panel = panel.child(menu_item(
            ("menu", rename_id),
            "✎ Rename area",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      w: &mut gpui::Window,
                      cx| {
                    state.menu = None;
                    state.open_area_rename(
                        rel_rename.clone(),
                        include,
                        index,
                        w,
                        cx,
                    );
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", delete_id),
            "🗑 Delete area",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.remove_image_mask(&rel, include, index, cx);
                    cx.notify();
                },
            ),
        ));
        panel
    }

    fn append_menu_image_text_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        rel: String,
        index: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rel_retranslate = rel.clone();
        let busy = self.image_text_loading.contains(&rel)
            || self.image_translate_loading.contains(&rel);
        panel = panel.child(menu_item(
            ("menu", 0),
            "♻ Retranslate string",
            !busy,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.retranslate_image_text_item(
                        rel_retranslate.clone(),
                        index,
                        cx,
                    );
                    cx.notify();
                },
            ),
        ));
        let rel_edit = rel.clone();
        panel = panel.child(menu_item(
            ("menu", 1),
            "✎ Edit text manually…",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      w: &mut gpui::Window,
                      cx| {
                    state.menu = None;
                    state.open_image_text_edit(
                        rel_edit.clone(),
                        index,
                        w,
                        cx,
                    );
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", 2),
            "Hide text",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.hide_image_text(&rel, index, cx);
                    cx.notify();
                },
            ),
        ));
        panel
    }
}
