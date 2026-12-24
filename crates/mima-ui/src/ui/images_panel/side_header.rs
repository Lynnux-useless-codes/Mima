impl AppState {
    fn render_image_side_header(
        &self,
        rel_path: &str,
        regions: &[ImageTextRegion],
        loading_text: bool,
        has_result: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let rel_path = rel_path.to_string();
                    let side_title = if loading_text {
                        "TEXT IN IMAGE · detecting…".to_string()
                    } else if has_result {
                        format!("TEXT IN IMAGE · {}", regions.len())
                    } else {
                        "TEXT IN IMAGE".to_string()
                    };
                    let translating_image = self.image_translate_loading.contains(&rel_path);
                    let all_translated = has_result
                        && !regions.is_empty()
                        && regions.iter().all(|r| {
                            !r.translation.as_deref().unwrap_or("").trim().is_empty()
                        });
                    let image_applied = self.image_is_applied(&rel_path);
                    let image_apply_busy =
                        self.image_apply_busy.as_deref() == Some(rel_path.as_str());
                    let mut side_header = gpui::div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(rgb(border()))
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_faint()))
                                        .child(side_title),
                                ),
                        );
                    if (has_result && !regions.is_empty() && !loading_text)
                        || image_applied
                    {
                        let mut actions =
                            gpui::div().flex().items_center().gap_1().w_full();
                        if has_result && !regions.is_empty() && !loading_text {
                            let translate_label = if translating_image {
                                "⏳ Translating…"
                            } else if all_translated {
                                "♻ Re-translate"
                            } else {
                                "⚡ Translate"
                            };
                            actions = actions.child(
                                gpui::div()
                                    .id("translate-image-text-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if translating_image {
                                        rgb(text_faint())
                                    } else {
                                        rgb(text_primary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.translate_selected_image_text(cx);
                                        },
                                    ))
                                    .child(translate_label),
                            );
                        }
                        if image_applied {
                            actions = actions.child(
                                gpui::div()
                                    .id("undo-image-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(red()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if image_apply_busy {
                                        rgb(text_faint())
                                    } else {
                                        rgb(red())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.undo_selected_image(cx);
                                        },
                                    ))
                                    .child(if image_apply_busy {
                                        "↺ Restoring…"
                                    } else {
                                        "↺ Undo translation"
                                    }),
                            );
                        } else {
                            actions = actions.child(
                                gpui::div()
                                    .id("apply-image-btn")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(accent()))
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(if image_apply_busy {
                                        rgb(text_faint())
                                    } else {
                                        rgb(accent())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                            state.apply_selected_image(cx);
                                        },
                                    ))
                                    .child(if image_apply_busy {
                                        "Applying…"
                                    } else {
                                        "✓ Apply translation"
                                    }),
                            );
                        }
                        side_header = side_header.child(actions);
                    }
        side_header
    }
}
