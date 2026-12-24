impl AppState {
    fn render_settings_view(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut settings_view = gpui::div()
            .id("settings-root")
            .flex()
            .flex_col()
            .gap_5()
            .w_full()
            .flex_1()
            .min_h_0();

        // header
        settings_view = settings_view.child(
            gpui::div()
                .flex()
                .items_center()
                .w_full()
                .pb_4()
                .border_b_1()
                .border_color(rgb(border()))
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
                                .child("Settings"),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(
                                    "Choose one AI provider — Ollama (local), OpenCode (local/cloud models) or Claude (Anthropic API).",
                                ),
                        ),
                )
                .child(gpui::div().flex_1()),
        );
        let ai_card = self.render_settings_ai_card(w, cx);
        let tr_card = self.render_settings_translation_card(cx);
        let theme_card = self.render_settings_theme_card(cx);
        let storage_card = self.render_settings_storage_card(cx);
        let games_card = self.render_settings_games_card(w, cx);
        let mcp_card = self.render_settings_mcp_card(w, cx);
        let checks_card = self.render_settings_checks_card(cx);

        let mut settings_nav = gpui::div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(210.))
            .flex_shrink_0();

        let tabs = [
            (SettingsTab::Ai, "✦", "AI Engine"),
            (SettingsTab::Translation, "⇄", "Translation"),
            (SettingsTab::Appearance, "◐", "Appearance"),
            (SettingsTab::Storage, "▤", "Storage"),
            (SettingsTab::Games, "assets/svgs/cheats.svg@18", "Games"),
            (SettingsTab::Checks, "✓", "System Check"),
            (SettingsTab::Mcp, "⚡", "MCP Server"),
        ];
        for (index, (tab, icon, label)) in tabs.iter().copied().enumerate() {
            let selected = self.settings_tab == tab;
            settings_nav = settings_nav.child(
                gpui::div()
                    .id(("settings-tab", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(if selected { rgb(surface_alt()) } else { rgb(surface()) })
                    .border_1()
                    .border_color(if selected { rgb(border()) } else { rgb(surface()) })
                    .text_sm()
                    .font_weight(if selected {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        rgb(text_primary())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            state.settings_tab = tab;
                            if tab == SettingsTab::Checks {
                                state.run_system_checks(cx);
                            }
                            cx.notify();
                        },
                    ))
                    .child(
                        gpui::div()
                            .w_5()
                            .text_center()
                            .text_color(if selected {
                                rgb(accent())
                            } else {
                                rgb(text_faint())
                            })
                            .child(if icon.starts_with("assets/") {
                                gpui::img(icon)
                                    .w(px(18.))
                                    .h(px(18.))
                                    .into_any_element()
                            } else {
                                gpui::div().child(icon).into_any_element()
                            }),
                    )
                    .child(label),
            );
        }

        let selected_card = match self.settings_tab {
            SettingsTab::Ai => ai_card,
            SettingsTab::Translation => tr_card,
            SettingsTab::Appearance => theme_card,
            SettingsTab::Storage => storage_card,
            SettingsTab::Games => games_card,
            SettingsTab::Checks => checks_card,
            SettingsTab::Mcp => mcp_card,
        };

        let settings_content = gpui::div()
            .id("settings-content")
            .flex()
            .flex_col()
            .gap_4()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .pr_2()
            .child(selected_card);

        settings_view = settings_view.child(
            gpui::div()
                .flex()
                .gap_6()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(settings_nav)
                .child(settings_content),
        );
        settings_view
    }
}
