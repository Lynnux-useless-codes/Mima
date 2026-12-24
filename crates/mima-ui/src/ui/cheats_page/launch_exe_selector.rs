impl AppState {
    fn render_cheats_exe_selector(
        &self,
        selected_exe: Option<&str>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let exe_label = selected_exe
            .unwrap_or("No executable found")
            .to_string();
        let mut exe_col = gpui::div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("EXECUTABLE"),
            );
        exe_col = exe_col.child(
            gpui::div()
                .id("cheats-exe-dropdown")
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
                .border_color(if self.cheat_exe_dropdown_open {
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
                        state.cheat_exe_dropdown_open =
                            !state.cheat_exe_dropdown_open;
                        state.cheat_locale_dropdown_open = false;
                        cx.notify();
                    },
                ))
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .cjk_font_for(&exe_label)
                        .child(exe_label.clone()),
                )
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("▾"),
                ),
        );
        if self.cheat_exe_dropdown_open {
            let mut exe_menu = gpui::div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .w_full()
                .p_1()
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()));
            if self.cheat_executables.is_empty() {
                exe_menu = exe_menu.child(
                    gpui::div()
                        .px_2()
                        .py_2()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("No .exe, .sh, .py, or native launcher found in this game folder."),
                );
            } else {
                for exe in &self.cheat_executables {
                    let selected = selected_exe == Some(exe.as_str());
                    let click_exe = exe.clone();
                    exe_menu = exe_menu.child(
                        gpui::div()
                            .id(gpui::SharedString::new(format!(
                                "cheats-exe-option:{}",
                                exe
                            )))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .rounded_sm()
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
                            .on_click(cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.set_cheat_executable(
                                        click_exe.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .cjk_font_for(exe)
                                    .child(exe.clone()),
                            )
                            .child(if selected { "✓" } else { "" }),
                    );
                }
            }
            exe_col = exe_col.child(exe_menu);
        }
        exe_col
    }
}
