impl AppState {
    fn render_cheats_sidebar(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // ── Sidebar: Add game, search, game history ──
        let focused = self.cheat_search_focus.is_focused(w);
        let mut sidebar = gpui::div()
            .id("cheats-sidebar")
            .flex()
            .flex_col()
            .w(px(290.))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();

        sidebar = sidebar.child(
            gpui::div().px_3().pt_3().pb_2().child(
                gpui::div()
                    .id("cheats-add-game")
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(accent()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(0xFFFFFF))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.choose_cheat_game_folder(cx);
                        },
                    ))
                    .child("＋ Add game"),
            ),
        );
        sidebar = sidebar.child(
            gpui::div()
                .px_3()
                .pb_3()
                .border_b_1()
                .border_color(rgb(border_soft()))
                .child(cheat_search_input(
                    &self.cheat_search,
                    &self.cheat_search_edit,
                    "Search games, paths, cheats…",
                    &self.cheat_search_focus,
                    focused,
                    cx,
                )),
        );
        let mut filter_bar = gpui::div()
            .flex()
            .flex_wrap()
            .gap_1()
            .w_full()
            .px_3()
            .pt_3()
            .pb_1();
        for filter in CheatEngineFilter::ALL {
            let active = self.cheat_engine_filter == filter;
            filter_bar = filter_bar.child(
                gpui::div()
                    .id(gpui::SharedString::new(format!(
                        "cheat-engine-filter:{}",
                        filter.label()
                    )))
                    .px(px(7.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(rgb(if active { accent() } else { surface_alt() }))
                    .border_1()
                    .border_color(rgb(if active { accent() } else { border() }))
                    .text_xs()
                    .font_weight(if active {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(rgb(if active { 0xFFFFFF } else { text_secondary() }))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.opacity(0.9)
                        } else {
                            s.bg(rgb(border()))
                        }
                    })
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.cheat_engine_filter = filter;
                            state.cheat_hovered = None;
                            cx.notify();
                        },
                    ))
                    .child(filter.label()),
            );
        }
        sidebar = sidebar.child(filter_bar);
        sidebar = sidebar.child(
            gpui::div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .px_4()
                .pt_3()
                .pb_1()
                .child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .child("GAME HISTORY"),
                )
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!("{}", self.cheat_games.len())),
                ),
        );

        let mut visible: Vec<&CheatGameEntry> = self
            .cheat_games
            .iter()
            .filter(|game| {
                self.cheat_engine_filter.matches(&game.engine)
                    && cheat_game_matches_query(game, &self.cheat_search)
            })
            .collect();
        // Favorites stay pinned at the top, preserving recent order inside
        // each group (stable sort).
        visible.sort_by_key(|game| !game.favorite);
        let mut game_list = gpui::div()
            .id("cheats-game-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px_2()
            .pb_2();
        if self.cheat_games.is_empty() {
            game_list = game_list.child(
                gpui::div()
                    .px_3()
                    .py_3()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("No games yet. Click Add game to pick a game folder."),
            );
        } else if visible.is_empty() {
            game_list = game_list.child(
                gpui::div()
                    .px_3()
                    .py_3()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("No games match this search or engine filter."),
            );
        } else {
            for game in visible {
                game_list = game_list.child(self.render_cheat_game_row(game, cx));
            }
        }
        sidebar = sidebar.child(game_list);
        sidebar
    }
}
