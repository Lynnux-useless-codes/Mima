impl AppState {
    fn render_glossary_view(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let mut view = gpui::div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .flex_1()
            .min_h_0();

        view = view.child(
            gpui::div()
                .flex()
                .items_center()
                .w_full()
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_2xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .child("Glossary"),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Names, places and terms reused verbatim in every translation."),
                        ),
                )
                .child(gpui::div().flex_1())
                .child(
                    gpui::div()
                        .id("glossary-back-btn")
                        .mr_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.active_nav = NavPage::Projects;
                                state.show_projects = false;
                                cx.notify();
                            },
                        ))
                        .child("← Back to editor"),
                )
                .child(
                    gpui::div()
                        .id("glossary-add-btn")
                        .mr_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(cta_text()))
                        .bg(rgb(cta()))
                        .hover(|s| s.bg(rgb(cta_hover())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                state.open_glossary_edit(None, w, cx);
                            },
                        ))
                        .child("＋ Add term"),
                )
                .child(
                    gpui::div()
                        .id("glossary-import-btn")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(accent()))
                        .bg(rgb(surface_alt()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.import_glossary(cx);
                                cx.notify();
                            },
                        ))
                        .child("⬆ Import glossary.json"),
                ),
        );

        let mut card = gpui::div()
            .id("glossary-card")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();

        if self.glossary.entries.is_empty() {
            card = card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .w_full()
                    .py_16()
                    .child(
                        gpui::img("assets/svgs/glossary.svg@56")
                            .w(px(56.))
                            .h(px(56.)),
                    )
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .child("No glossary terms yet"),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("Import a glossary.json (for example from an XLibrary pack), \
                                    click Add term, or edit glossary.json in the project folder."),
                    ),
            );
        } else {
            card = card.child(
                gpui::div()
                    .flex()
                    .px_4()
                    .py_3()
                    .gap_4()
                    .border_b_1()
                    .border_color(rgb(border()))
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Source"),
                    )
                    .child(gpui::div().w_6())
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Target"),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("Character info"),
                    )
                    .child(gpui::div().w_6()),
            );

            let entries = std::sync::Arc::new(self.glossary.entries.clone());
            let weak = cx.entity().downgrade();
            card = card.child(
                gpui::uniform_list(
                    "glossary-list",
                    entries.len(),
                    move |range, _w, _cx: &mut App| {
                        let entries = entries.clone();
                        let weak = weak.clone();
                        range
                            .map(|i| {
                                let e = &entries[i];
                                let meta = e.metadata_summary();
                                let meta_text = if meta.is_empty() {
                                    "—".to_string()
                                } else {
                                    meta
                                };
                                let click_weak = weak.clone();
                                gpui::div()
                                    .id(("gl", i))
                                    .flex()
                                    .items_center()
                                    .h(px(36.))
                                    .w_full()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .px_4()
                                    .gap_4()
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_click(
                                        move |_ev: &gpui::ClickEvent,
                                              w: &mut gpui::Window,
                                              cx: &mut gpui::App| {
                                            let _ = click_weak.update(
                                                cx,
                                                |state: &mut AppState,
                                                 cx: &mut gpui::Context<AppState>| {
                                                    state.open_glossary_edit(Some(i), w, cx);
                                                },
                                            );
                                        },
                                    )
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .cjk_font_for(&e.source)
                                            .text_color(rgb(text_secondary()))
                                            .child(e.source.clone()),
                                    )
                                    .child(
                                        gpui::div()
                                            .w_6()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("→"),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .cjk_font_for(&e.target)
                                            .text_color(rgb(text_primary()))
                                            .child(e.target.clone()),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .cjk_font_for(&meta_text)
                                            .text_color(rgb(text_faint()))
                                            .child(meta_text),
                                    )
                                    .child(
                                        gpui::div()
                                            .w_6()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("✎"),
                                    )
                            })
                            .collect()
                    },
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            );
        }

        if let Some(character_card) = self.render_glossary_characters_card(cx) {
            view = view.child(character_card);
        }
        view = view.child(card);
        view
    }
}
