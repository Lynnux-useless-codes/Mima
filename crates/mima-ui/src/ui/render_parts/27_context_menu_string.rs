impl AppState {
    fn append_menu_string_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        idx: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let has_translation = self
            .table
            .as_ref()
            .and_then(|t| t.strings.get(idx))
            .and_then(|s| s.translation.as_deref())
            .map(|s| !s.is_empty())
            .unwrap_or(false);

        let hover_weak = cx.entity().downgrade();
        panel = panel.child(with_submenu_hover(
            menu_item(
                ("menu", 0),
                "⚡ Translate this string ▸",
                true,
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        if let Some(menu) = state.menu.as_mut() {
                            menu.submenu_open = true;
                        }
                        cx.notify();
                    },
                ),
            ),
            hover_weak,
        ));
        panel = panel.child(menu_item(
            ("menu", 6),
            "♻ Re-translate this string",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.translate_indices_with(
                        vec![idx],
                        "1 string (re-translate)".into(),
                        None,
                        cx,
                    );
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_item(
            ("menu", 7),
            "Check pronouns/perspective",
            has_translation,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.review_pronoun_string(idx, cx);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_item(
            ("menu", 1),
            "✎ Edit translation",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      w: &mut gpui::Window,
                      cx| {
                    state.menu = None;
                    let current = state
                        .table
                        .as_ref()
                        .and_then(|t| t.strings.get(idx))
                        .and_then(|s| s.translation.clone())
                        .unwrap_or_default();
                    let cursor = current.chars().count();
                    state.editing =
                        Some(EditState::new(idx, current, cursor));
                    let h = state
                        .edit_focus
                        .get_or_insert_with(|| cx.focus_handle())
                        .clone();
                    h.focus(w);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_item(
            ("menu", 2),
            "＝ Set translation to source",
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.set_translation_to_source(idx, cx);
                    cx.notify();
                },
            ),
        ));
        // Copy source to the clipboard.
        let copy_weak = cx.entity().downgrade();
        panel = panel.child(menu_item(
            ("menu", 3),
            "⧉ Copy source",
            true,
            move |_ev: &gpui::ClickEvent,
                  _w: &mut gpui::Window,
                  cx: &mut App| {
                let src = copy_weak
                    .update(cx, |state: &mut Self, _cx| {
                        state.menu = None;
                        state
                            .table
                            .as_ref()
                            .and_then(|t| t.strings.get(idx))
                            .map(|s| s.source.clone())
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();
                if !src.is_empty() {
                    cx.write_to_clipboard(
                        gpui::ClipboardItem::new_string(src),
                    );
                }
            },
        ));
        panel = panel.child(menu_item_with_icon(
            ("menu", 5),
            "assets/svgs/glossary.svg@22",
            "Add translation to glossary",
            has_translation,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.add_to_glossary(idx);
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", 4),
            "🗑 Discard translation",
            has_translation,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.discard_translation(idx, cx);
                    cx.notify();
                },
            ),
        ));
        panel
    }

    fn append_menu_string_range_items(
        &self,
        mut panel: gpui::Stateful<gpui::Div>,
        a: usize,
        b: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let n = b.saturating_sub(a) + 1;
        let hover_weak = cx.entity().downgrade();
        panel = panel.child(with_submenu_hover(
            menu_item(
                ("menu", 0),
                &format!("⚡ Translate {n} strings ▸"),
                true,
                cx.listener(
                    move |state: &mut Self,
                          _ev: &gpui::ClickEvent,
                          _w,
                          cx| {
                        if let Some(menu) = state.menu.as_mut() {
                            menu.submenu_open = true;
                        }
                        cx.notify();
                    },
                ),
            ),
            hover_weak,
        ));
        panel = panel.child(menu_item(
            ("menu", 2),
            &format!("♻ Re-translate {n} strings"),
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.translate_indices_with(
                        (a..=b).collect(),
                        format!("{n} strings (re-translate)"),
                        None,
                        cx,
                    );
                    cx.notify();
                },
            ),
        ));
        panel = panel.child(menu_divider());
        panel = panel.child(menu_item(
            ("menu", 1),
            &format!("🗑 Discard translations ({n})"),
            true,
            cx.listener(
                move |state: &mut Self,
                      _ev: &gpui::ClickEvent,
                      _w,
                      cx| {
                    state.menu = None;
                    state.discard_range(a, b, cx);
                    cx.notify();
                },
            ),
        ));
        panel
    }
}
