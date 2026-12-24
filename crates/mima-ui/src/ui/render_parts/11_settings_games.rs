impl AppState {
    fn render_settings_games_card(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let games_prefix_focused = self.games_prefix_focus.is_focused(&*w);
        let games_prefix_preview = mima_core::launcher::resolve_home_path(
            self.games_prefix_input.trim(),
        )
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
        let games_card = gpui::div()
            .id("games-card")
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(960.))
            .flex_shrink_0()
            .px_4()
            .py_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child("GAME PREFIXES"),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Default Wine/Proton prefix used when launching games from the Cheats tab unless a game enables its own prefix. `~` expands to your home folder."),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w_full()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("DEFAULT PREFIX PATH"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .child(settings_text_input(
                                SettingsInputField::GamesPrefix,
                                &self.games_prefix_input,
                                &self.games_prefix_edit,
                                &self.games_prefix_focus,
                                games_prefix_focused,
                                cx,
                            ))
                            .child(
                                gpui::div()
                                    .id("settings-games-prefix-apply")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(cta()))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(cta_text()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(cta_hover())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.apply_games_prefix(cx);
                                        },
                                    ))
                                    .child("Apply"),
                            )
                            .child(
                                gpui::div()
                                    .id("settings-games-prefix-reset")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(surface_alt()))
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.reset_games_prefix_default(cx);
                                        },
                                    ))
                                    .child("Reset"),
                            ),
                    )
                    .child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!(
                                "Resolved: {}",
                                games_prefix_preview
                                    .unwrap_or_else(|| "(invalid path)".into())
                            )),
                    ),
            )
            .child(gpui::div().h(px(1.)).bg(rgb(border())))
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("In Cheats → Launch options each game can switch to its own prefix: ~/Games/Prefix/Mima/<game-id-or-name>. Mima uses a Steam app ID, DLsite code, or Mima project ID when available; otherwise it sanitizes the game name."),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Changing the default does not move existing prefixes. Prefix folders are created automatically on first launch if missing."),
            );
        games_card
    }
}
