impl AppState {
    fn render_cheats_game_header(
        &self,
        selected_path: &str,
        name: &str,
        engine_label: &str,
        save_hop: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut header_card = gpui::div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .p_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .cjk_font_for(name)
                            .child(name.to_string()),
                    )
                    .child(
                        gpui::div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .child(engine_label.to_string()),
                    ),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .cjk_font_for(selected_path)
                    .child(selected_path.to_string()),
            );
        let mut action_row = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .pt_1();
        action_row = action_row.child(
            gpui::div()
                .id("cheats-refresh-game")
                .flex()
                .items_center()
                .gap_1()
                .px_3()
                .py(px(6.))
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()))
                .text_xs()
                .text_color(rgb(text_secondary()))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(border())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.refresh_cheat_selection(cx);
                    },
                ))
                .child("↻ Refresh engine / saves"),
        );
        if let Some(save) = save_hop {
            let save_path = std::path::Path::new(&save);
            let save_name = save_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| save.clone());
            let save_label = if self.cheat_selected_save_from_prefix {
                let parent = save_path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned());
                match parent {
                    Some(parent) => format!("prefix save: {parent}/{save_name}"),
                    None => format!("prefix save: {save_name}"),
                }
            } else {
                format!("save found: {save_name}")
            };
            action_row = action_row.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .child(
                        gpui::div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .cjk_font_for(&save_label)
                            .child(save_label),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-open-save-editor")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_4()
                            .py(px(6.))
                            .rounded_md()
                            .bg(rgb(accent()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                    _ev: &gpui::ClickEvent,
                                    _w,
                                    cx| {
                                    state.open_cheat_game_save_in_editor(cx);
                                },
                            ))
                            .child("Open in Save Editor ↗"),
                    ),
            );
        } else {
            action_row = action_row.child(
                gpui::div()
                    .flex_1()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("No supported save file found inside this game folder or its Wine/Proton prefix."),
            );
        }
        header_card = header_card.child(action_row);
        header_card
    }
}
