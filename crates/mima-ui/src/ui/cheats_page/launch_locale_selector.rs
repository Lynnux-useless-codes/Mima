impl AppState {
    fn render_cheats_locale_selector(
        &self,
        selected_locale: Option<&str>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let locale_label = cheat_locale_label(selected_locale);
        let mut locale_col = gpui::div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("LOCALE (LANG / LC_ALL)"),
            );
        locale_col = locale_col.child(
            gpui::div()
                .id("cheats-locale-dropdown")
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .w_full()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(if self.cheat_locale_dropdown_open {
                    rgb(accent())
                } else {
                    rgb(border())
                })
                .text_sm()
                .text_color(rgb(text_primary()))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(border())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.cheat_locale_dropdown_open =
                            !state.cheat_locale_dropdown_open;
                        state.cheat_exe_dropdown_open = false;
                        cx.notify();
                    },
                ))
                .child(locale_label.clone())
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("▾"),
                ),
        );
        if self.cheat_locale_dropdown_open {
            let weak = cx.entity().downgrade();
            let selected_for_list = selected_locale.map(str::to_string);
            let row_count = CHEAT_LOCALE_OPTIONS.len();
            let list_height = ((row_count as f32) * 26.0).min(240.0);
            let list = gpui::uniform_list(
                "cheats-locale-options",
                row_count,
                move |range, _w, _cx| {
                    let weak = weak.clone();
                    let selected_for_list = selected_for_list.clone();
                    range
                        .map(|i| {
                            let (label, code) = CHEAT_LOCALE_OPTIONS[i];
                            let selected =
                                selected_for_list.as_deref() == code;
                            let code_value = code.map(str::to_string);
                            let click_weak = weak.clone();
                            let option_id = format!(
                                "cheats-locale-option:{}",
                                code.unwrap_or("system")
                            );
                            gpui::div()
                                .id(gpui::SharedString::new(option_id))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .w_full()
                                .h(px(26.))
                                .px_2()
                                .pr_3()
                                .bg(rgb(if selected {
                                    surface()
                                } else {
                                    surface_alt()
                                }))
                                .text_xs()
                                .text_color(rgb(if selected {
                                    accent()
                                } else {
                                    text_secondary()
                                }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(surface())))
                                .on_click(move |_ev: &gpui::ClickEvent,
                                                _w: &mut gpui::Window,
                                                cx: &mut gpui::App| {
                                    let Some(entity) = click_weak.upgrade()
                                    else {
                                        return;
                                    };
                                    let _ = entity.update(
                                        cx,
                                        |state: &mut AppState,
                                         cx: &mut gpui::Context<AppState>| {
                                            state.set_cheat_locale(
                                                code_value.clone(),
                                                cx,
                                            );
                                        },
                                    );
                                })
                                .child(format!(
                                    "{}{}",
                                    label,
                                    code.map(|c| format!("  ({c})"))
                                        .unwrap_or_default()
                                ))
                                .child(if selected { "✓" } else { "" })
                        })
                        .collect::<Vec<_>>()
                },
            )
            .w_full()
            .h(px(list_height))
            .track_scroll(self.cheat_locale_scroll.clone());

            let mut locale_wrap = gpui::div()
                .id("cheats-locale-menu-wrap")
                .relative()
                .flex()
                .w_full()
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()))
                .overflow_hidden()
                .on_scroll_wheel(cx.listener(
                    |_state: &mut Self,
                     _ev: &gpui::ScrollWheelEvent,
                     _w,
                     cx| {
                        // Scrolling the locale dropdown must not also
                        // scroll the page behind it.
                        cx.stop_propagation();
                    },
                ))
                .child(list);
            let locale_content_height = (row_count as f32) * 26.0;
            if let Some(geom) = scrollbar_geom_for_content(
                &self.cheat_locale_scroll.0.borrow(),
                locale_content_height,
                list_height,
            ) {
                locale_wrap = locale_wrap.child(scrollbar_overlay(
                    geom,
                    self.cheat_locale_scroll.clone(),
                    ScrollTarget::CheatLocale,
                    cx.entity().downgrade(),
                    self.scroll_drag.map(|d| d.target)
                        == Some(ScrollTarget::CheatLocale),
                ));
            }
            locale_col = locale_col.child(locale_wrap);
        }
        locale_col
    }
}
