impl AppState {
    fn append_ai_claude_fields(
        &self,
        mut ai_card: gpui::Stateful<gpui::Div>,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let status_dot = match &self.models_status {
            ModelsStatus::Loaded => rgb(green()),
            ModelsStatus::Loading => rgb(yellow()),
            ModelsStatus::Error(_) => rgb(red()),
            ModelsStatus::NotLoaded => rgb(text_faint()),
        };
        let claude_url_focused = self.claude_url_focus.is_focused(&*w);
        let claude_api_key_focused = self.claude_api_key_focus.is_focused(&*w);
        let claude_endpoint = self.settings.provider_config().handler().endpoint;
        // Claude (Anthropic Messages API) + API key.
        ai_card = ai_card
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Claude API"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_primary()))
                            .child(claude_endpoint.clone()),
                    )
                    .child(gpui::div().w_2().h_2().rounded_full().bg(status_dot)),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("API BASE URL"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(settings_text_input(
                                SettingsInputField::ClaudeUrl,
                                &self.claude_url_input,
                                &self.claude_url_edit,
                                &self.claude_url_focus,
                                claude_url_focused,
                                cx,
                            ))
                            .child(
                                gpui::div()
                                    .id("claude-url-apply")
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
                                            state.apply_claude_settings(cx);
                                        },
                                    ))
                                    .child("Save"),
                            )
                            .child(
                                gpui::div()
                                    .id("claude-url-default")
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
                                            state.reset_claude_url(cx);
                                        },
                                    ))
                                    .child("Default URL"),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("API KEY"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(settings_text_input(
                                SettingsInputField::ClaudeApiKey,
                                &self.claude_api_key_input,
                                &self.claude_api_key_edit,
                                &self.claude_api_key_focus,
                                claude_api_key_focused,
                                cx,
                            ))
                            .child(
                                gpui::div()
                                    .id("claude-api-key-apply")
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
                                            state.apply_claude_settings(cx);
                                        },
                                    ))
                                    .child("Save"),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Uses Anthropic's Messages API with x-api-key auth. Paste a key from console.anthropic.com; models load from /v1/models. Token usage is recorded exactly in Analytics."),
            );
        ai_card
    }
}
