impl AppState {
    fn append_ai_opencode_fields(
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
        let opencode_url_focused = self.opencode_url_focus.is_focused(&*w);
        let opencode_password_focused = self.opencode_password_focus.is_focused(&*w);
        let opencode_endpoint = self.settings.provider_config().handler().endpoint;
        // OpenCode server + optional credentials. Blank URL/password
        // auto-discovers the local `opencode serve` service.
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
                            .child("OpenCode server"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_primary()))
                            .child(opencode_endpoint.clone()),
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
                            .child("SERVER URL"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(settings_text_input(
                                SettingsInputField::OpenCodeUrl,
                                &self.opencode_url_input,
                                &self.opencode_url_edit,
                                &self.opencode_url_focus,
                                opencode_url_focused,
                                cx,
                            ))
                            .child(
                                gpui::div()
                                    .id("opencode-url-apply")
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
                                            state.apply_opencode_settings(cx);
                                        },
                                    ))
                                    .child("Save"),
                            )
                            .child(
                                gpui::div()
                                    .id("opencode-use-local")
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
                                            state.reset_opencode_local_service(cx);
                                        },
                                    ))
                                    .child("Local service"),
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
                            .child("PASSWORD"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(settings_text_input(
                                SettingsInputField::OpenCodePassword,
                                &self.opencode_password_input,
                                &self.opencode_password_edit,
                                &self.opencode_password_focus,
                                opencode_password_focused,
                                cx,
                            ))
                            .child(
                                gpui::div()
                                    .id("opencode-password-apply")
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
                                            state.apply_opencode_settings(cx);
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
                    .child("Leave URL and password blank to use the local OpenCode service (~/.local/state/opencode/service.json). Start it with `opencode serve` if needed."),
            )
            .child(gpui::div().h(px(1.)).w_full().bg(rgb(border())))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("USAGE & LIMITS"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("refresh-usage-btn")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .text_color(rgb(accent()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.fetch_usage(cx);
                                    cx.notify();
                                },
                            ))
                            .child("↻ Refresh"),
                    ),
            );

        ai_card = match &self.ai_usage_status {
            ModelsStatus::NotLoaded => ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Usage info not loaded yet."),
            ),
            ModelsStatus::Loading => ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Loading OpenCode usage and plan limits…"),
            ),
            ModelsStatus::Error(e) => ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(red()))
                    .child(format!("Usage unavailable: {e}")),
            ),
            ModelsStatus::Loaded => {
                if let Some(usage) = self.ai_usage.as_ref() {
                    let mut body = gpui::div().flex().flex_col().gap_2();
                    if let Some(go) = &usage.go {
                        body = body
                            .child(usage_meter_line("Rolling", &go.rolling))
                            .child(usage_meter_line("Weekly", &go.weekly))
                            .child(usage_meter_line("Monthly", &go.monthly));
                    } else if usage.note.is_none() {
                        body = body.child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_faint()))
                                .child("OpenCode Go plan usage is not available for this credential/server."),
                        );
                    }
                    for budget in &usage.budgets {
                        let reset = budget
                            .resets_at_ms
                            .map(|ms| format!(" · resets {}", format_reset_eta(ms)))
                            .unwrap_or_default();
                        let label = if budget.id.trim().is_empty() {
                            "Console budget".to_string()
                        } else {
                            format!("Console budget {}", budget.id)
                        };
                        body = body.child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(format!(
                                    "{label}: {} spent of {}{reset}",
                                    format_usd_amount(budget.spent_usd),
                                    format_usd_amount(budget.limit_usd),
                                )),
                        );
                    }
                    if let Some(t) = &usage.session_tokens {
                        let total = t
                            .input
                            .saturating_add(t.output)
                            .saturating_add(t.reasoning);
                        body = body.child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(format!(
                                    "Tokens used in OpenCode local sessions: {} total ({} input · {} output · {} reasoning · {} cache read)",
                                    format_token_count(total),
                                    format_token_count(t.input),
                                    format_token_count(t.output),
                                    format_token_count(t.reasoning),
                                    format_token_count(t.cache_read),
                                )),
                        );
                    }
                    if let Some(m) = &usage.selected_model {
                        body = body.child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(format!(
                                    "Selected model {}/{}: {} tokens ({} in · {} out · {} reasoning) · {} steps",
                                    m.provider_id,
                                    m.model_id,
                                    format_token_count(
                                        m.tokens.input
                                            .saturating_add(m.tokens.output)
                                            .saturating_add(m.tokens.reasoning)
                                    ),
                                    format_token_count(m.tokens.input),
                                    format_token_count(m.tokens.output),
                                    format_token_count(m.tokens.reasoning),
                                    m.steps,
                                )),
                        );
                    }
                    if let Some(cost) = usage.session_cost {
                        if cost > 0.0 {
                            body = body.child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child(format!(
                                        "OpenCode local session cost: {}",
                                        format_usd_amount(cost)
                                    )),
                            );
                        }
                    }
                    body = body.child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Go meters include every request on the OpenCode Go key, including Mima's. Token totals are from OpenCode's local session history. OpenCode free (`opencode/*`) models are CLI-only and unavailable through the API/server; use Go or another provider."),
                    );
                    if let Some(note) = &usage.note {
                        body = body.child(
                            gpui::div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(rgb(yellow()))
                                .child(note.clone()),
                        );
                    }
                    ai_card.child(body)
                } else {
                    ai_card.child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("No usage information returned."),
                    )
                }
            }
        };
        ai_card
    }
}
