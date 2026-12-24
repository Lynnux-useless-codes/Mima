impl AppState {
    fn render_cheats_main_panel(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut main = gpui::div()
            .id("cheats-main")
            .flex()
            .flex_col()
            .gap_4()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .pr_1();

        if let Some(selected_path) = self.cheat_selected.as_deref() {
            let entry = self.cheat_games.iter().find(|g| g.path == selected_path);
            let name = entry
                .map(|g| g.name.clone())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| {
                    std::path::Path::new(selected_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| selected_path.to_string())
                });
            if !self.cheat_selected_exists {
                main = main.child(self.render_cheats_missing_game(selected_path, cx));
            } else {
                let selected_root = PathBuf::from(selected_path);
                let engine_label = self.cheat_selected_engine.label();
                let save_hop = self.cheat_selected_save.clone();
                main = main.child(self.render_cheats_game_header(
                    selected_path,
                    &name,
                    engine_label,
                    save_hop,
                    cx,
                ));
                main = main.child(self.render_cheats_launch_card(selected_path, &name, cx));
                for child in self.render_cheats_installable_children(
                    &selected_root,
                    engine_label,
                    cx,
                ) {
                    main = main.child(child);
                }
            }
        } else {
            main = main.child(self.render_cheats_no_game_selected());
        }
        main
    }

    fn render_cheats_missing_game(
        &self,
        selected_path: &str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let relink_path = selected_path.to_string();
        let remove_path = selected_path.to_string();
        gpui::div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .w_full()
            .py_16()
            .px_6()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .text_2xl()
                    .text_color(rgb(text_faint()))
                    .child("📁"),
            )
            .child(
                gpui::div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_secondary()))
                    .child("Game folder not found"),
            )
            .child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .cjk_font_for(selected_path)
                    .child(selected_path.to_string()),
            )
            .child(
                gpui::div()
                    .max_w(px(520.))
                    .text_center()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("The folder may have been moved or renamed. Relink it to keep its launch options, favorite status and history entry."),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("cheats-relink-game")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_4()
                            .py(px(7.))
                            .rounded_md()
                            .bg(rgb(accent()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.choose_relink_cheat_game(
                                        relink_path.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child("🔗 Relink folder…"),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-remove-missing-game")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_4()
                            .py(px(7.))
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.remove_cheat_game(
                                        remove_path.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child("Remove from history"),
                    ),
            )
    }

    fn render_cheats_no_game_selected(&self) -> gpui::Div {
        gpui::div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .w_full()
            .py_16()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::img("assets/svgs/cheats.svg@56")
                    .w(px(56.))
                    .h(px(56.)),
            )
            .child(
                gpui::div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_primary()))
                    .child("No game selected"),
            )
            .child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Click Add game in the sidebar and choose a game folder. Mima detects its engine and lists installable cheats."),
            )
    }
}
