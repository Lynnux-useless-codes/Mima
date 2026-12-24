impl AppState {
    fn render_cheats_prefix_selector(
        &self,
        selected_path: &str,
        name: &str,
        use_own_prefix: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let own_prefix_path = self.cheat_own_prefix(selected_path, name);
        let default_prefix_path = self.settings.games_prefix.clone();
        let effective_prefix = if use_own_prefix {
            own_prefix_path.clone()
        } else {
            default_prefix_path.clone()
        };
        let resolved_prefix = mima_core::launcher::resolve_home_path(
            effective_prefix.trim(),
        )
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "(invalid path)".into());
        let default_tip = format!(
            "Use the default Wine/Proton prefix from Settings → Games ({}).",
            default_prefix_path
        );
        let own_tip = format!(
            "Use a separate Wine/Proton prefix for this game ({}). Mima uses a game ID when it can find one (Steam app ID, DLsite code, or Mima project ID) and otherwise sanitizes the game name.",
            own_prefix_path
        );
        let default_btn = gpui::div()
            .id("cheats-prefix-default")
            .flex()
            .items_center()
            .justify_center()
            .px_3()
            .py(px(6.))
            .rounded_md()
            .bg(rgb(if !use_own_prefix {
                accent()
            } else {
                surface_alt()
            }))
            .border_1()
            .border_color(rgb(if !use_own_prefix {
                accent()
            } else {
                border()
            }))
            .text_xs()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(if !use_own_prefix {
                0xFFFFFF
            } else {
                text_secondary()
            }))
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .on_click(cx.listener(
                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                    state.update_selected_cheat_game(cx, |entry| {
                        entry.use_own_prefix = false;
                    });
                    state.refresh_cheat_selection(cx);
                },
            ))
            .tooltip(move |_w, cx| {
                let text = default_tip.clone();
                cx.new(move |_| CheatTooltip { text }).into()
            })
            .child("Default prefix");
        let own_btn = gpui::div()
            .id("cheats-prefix-own")
            .flex()
            .items_center()
            .justify_center()
            .px_3()
            .py(px(6.))
            .rounded_md()
            .bg(rgb(if use_own_prefix {
                accent()
            } else {
                surface_alt()
            }))
            .border_1()
            .border_color(rgb(if use_own_prefix {
                accent()
            } else {
                border()
            }))
            .text_xs()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(if use_own_prefix {
                0xFFFFFF
            } else {
                text_secondary()
            }))
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .on_click(cx.listener(
                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                    state.update_selected_cheat_game(cx, |entry| {
                        entry.use_own_prefix = true;
                    });
                    state.refresh_cheat_selection(cx);
                },
            ))
            .tooltip(move |_w, cx| {
                let text = own_tip.clone();
                cx.new(move |_| CheatTooltip { text }).into()
            })
            .child("Own prefix");
        let prefix_col = gpui::div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("PREFIX"),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(default_btn)
                    .child(own_btn),
            )
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child(format!(
                        "Using: {effective_prefix} → {resolved_prefix}"
                    )),
            );
        prefix_col
    }
}
