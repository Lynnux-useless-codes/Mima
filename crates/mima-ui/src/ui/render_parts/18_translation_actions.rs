impl AppState {
    fn append_translation_header_actions(
        &self,
        mut header: gpui::Div,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        // Translate split button: main action + options menu
        if !self.ai_running
            && !self.pronoun_review_running
            && self.mcp_job.is_none()
            && !self.external_translation_running()
        {
            header = header.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        gpui::div()
                            .id("translate-btn")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .bg(rgb(cta()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.translate_section(cx);
                                },
                            ))
                            .child(format!(
                                "⚡ Translate: {}",
                                self.selected_file.clone().unwrap_or_default()
                            )),
                    )
                    .child(
                        gpui::div()
                            .id("translate-menu-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_7()
                            .py_2()
                            .bg(rgb(cta()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(
                                    |state: &mut Self,
                                     ev: &gpui::MouseDownEvent,
                                     _w,
                                     cx| {
                                        let x: f32 = ev.position.x.into();
                                        let y: f32 = ev.position.y.into();
                                        state.menu = Some(ContextMenuState {
                                            target: MenuTarget::TranslateButton,
                                            x,
                                            y,
                                            submenu_open: false,
                                        });
                                        cx.notify();
                                    },
                                ),
                            )
                            .child("▾"),
                    ),
            );
        } else if self.pronoun_review_running {
            header = header.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Pronoun review running…"),
                    ),
            );
        } else if let Some(job) = self.mcp_job.clone() {
            header = header.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child(job.text()),
                    )
                    .child(
                        gpui::div()
                            .id("mcp-cancel-btn")
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(red()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.cancel_mcp_translation(cx);
                                },
                            ))
                            .child("⏹ Cancel"),
                    ),
            );
        } else if self.external_translation_running() {
            header = header.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("⚡ MCP translation running…"),
                    ),
            );
        } else {
            header = header.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child(self.ai_status_text()),
                    )
                    .child(
                        gpui::div()
                            .id("ai-pause-btn")
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_primary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    if let Some(c) = &state.ai_control {
                                        if state.ai_paused {
                                            c.resume();
                                            state.ai_paused = false;
                                            if let Some(paused_at) =
                                                state.ai_paused_at.take()
                                            {
                                                state.ai_paused_total +=
                                                    paused_at.elapsed();
                                            }
                                            state.recompute_eta();
                                        } else {
                                            c.pause();
                                            state.ai_paused = true;
                                            state.ai_paused_at =
                                                Some(std::time::Instant::now());
                                        }
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(if self.ai_paused { "▶ Resume" } else { "⏸ Pause" }),
                    )
                    .child(
                        gpui::div()
                            .id("ai-cancel-btn")
                            .px_3()
                            .py_2()
                            .bg(rgb(surface_alt()))
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(red()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    if let Some(c) = &state.ai_control {
                                        c.cancel();
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("✕ Cancel"),
                    ),
            );
        }
        header
    }
}
