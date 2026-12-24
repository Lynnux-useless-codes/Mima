impl AppState {
    fn render_settings_mcp_card(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (mcp_dot, mcp_label) = match &self.mcp_status {
            McpStatus::Listening => (green(), "Listening"),
            McpStatus::Error(_) => (red(), "Error"),
        };
        let mcp_port = self.settings.mcp_port;
        let endpoint = mcp_endpoint(mcp_port);
        let port_focused = self
            .mcp_port_focus
            .as_ref()
            .map(|h| h.is_focused(&*w))
            .unwrap_or(false);

        let mut mcp_card = gpui::div()
            .id("mcp-card")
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
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("SERVER"),
                    )
                    .child(gpui::div().flex_1())
                    .child(gpui::div().w_2().h_2().rounded_full().bg(rgb(mcp_dot)))
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .child(mcp_label),
                    ),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Read project data, inspect/edit direct save files (confirmed writes keep .bak), and start translations from AI clients while Mima is open."),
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
                            .child("ENDPOINT"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(surface_alt()))
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(endpoint.clone()),
                            )
                            .child(self.copy_button(
                                "copy-mcp-endpoint",
                                endpoint.clone(),
                                "MCP endpoint copied",
                                cx,
                            )),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Port"),
                    )
                    .child(gpui::div().flex_1())
                    .child({
                        let mut input = gpui::div()
                            .id("mcp-port-input")
                            .w_20()
                            .flex()
                            .justify_center()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(if port_focused {
                                rgb(accent())
                            } else {
                                rgb(border())
                            })
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .on_key_down(cx.listener(
                                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                                    if state.mcp_port_edit.is_none() {
                                        state.mcp_port_edit =
                                            Some(state.settings.mcp_port.to_string());
                                    }
                                    let key = ev.keystroke.key.clone();
                                    let ch = ev.keystroke.key_char.clone();
                                    match key.as_str() {
                                        "escape" => state.mcp_port_edit = None,
                                        "enter" => state.apply_mcp_port(cx),
                                        "backspace" => {
                                            if let Some(buf) = state.mcp_port_edit.as_mut() {
                                                buf.pop();
                                            }
                                        }
                                        _ if !ev.keystroke.modifiers.control
                                            && !ev.keystroke.modifiers.alt =>
                                        {
                                            if let Some(t) = ch {
                                                if let Some(buf) =
                                                    state.mcp_port_edit.as_mut()
                                                {
                                                    for c in t.chars() {
                                                        if c.is_ascii_digit()
                                                            && buf.len() < 5
                                                        {
                                                            buf.push(c);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                    cx.notify();
                                },
                            ))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(
                                    |state: &mut Self,
                                     _ev: &gpui::MouseDownEvent,
                                     w: &mut gpui::Window,
                                     cx| {
                                        if state.mcp_port_edit.is_none() {
                                            state.mcp_port_edit = Some(
                                                state.settings.mcp_port.to_string(),
                                            );
                                        }
                                        let h = state
                                            .mcp_port_focus
                                            .get_or_insert_with(|| cx.focus_handle())
                                            .clone();
                                        h.focus(w);
                                        cx.notify();
                                    },
                                ),
                            )
                            .child(
                                self.mcp_port_edit
                                    .clone()
                                    .unwrap_or_else(|| self.settings.mcp_port.to_string()),
                            );
                        if let Some(h) = &self.mcp_port_focus {
                            input = input.track_focus(h);
                        }
                        input
                    })
                    .child(
                        gpui::div()
                            .id("mcp-port-apply")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.apply_mcp_port(cx);
                                },
                            ))
                            .child("Apply"),
                    ),
            )
            .child(gpui::div().h(px(1.)).bg(rgb(border())))
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("ADD TO YOUR AI CLIENT"),
            );

        if let McpStatus::Error(e) = &self.mcp_status {
            mcp_card = mcp_card.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(red()))
                    .child(e.clone()),
            );
            mcp_card = mcp_card.child(
                gpui::div()
                    .id("mcp-retry")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .text_color(rgb(accent()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            let (status, server) =
                                start_mcp_server(state.settings.mcp_port);
                            let (kind, message) = match &status {
                                McpStatus::Listening => {
                                    (ToastKind::Info, "MCP server started")
                                }
                                McpStatus::Error(_) => {
                                    (ToastKind::Error, "MCP server could not start")
                                }
                            };
                            state.mcp_status = status;
                            state.mcp_server = server;
                            state.toast(kind, message, cx);
                            cx.notify();
                        },
                    ))
                    .child("Retry"),
            );
        }

        let clients_left = gpui::div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(self.mcp_client_row(
                "OpenCode",
                "CLI command",
                "copy-mcp-opencode",
                opencode_mcp_command(mcp_port),
                "OpenCode command copied",
                cx,
            ))
            .child(self.mcp_client_row(
                "Claude Code",
                "CLI command",
                "copy-mcp-claude",
                claude_mcp_command(mcp_port),
                "Claude Code command copied",
                cx,
            ))
            .child(self.mcp_client_row(
                "Antigravity",
                "merge into mcp_config.json",
                "copy-mcp-antigravity",
                antigravity_mcp_config(mcp_port),
                "Antigravity config copied",
                cx,
            ));

        let clients_right = gpui::div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(self.mcp_client_row(
                "ChatGPT / Codex",
                "merge into config.toml",
                "copy-mcp-codex",
                codex_mcp_config(mcp_port),
                "Codex config copied",
                cx,
            ))
            .child(self.mcp_client_row(
                "Other MCP clients",
                "generic JSON",
                "copy-mcp-generic",
                generic_mcp_config(mcp_port),
                "Generic MCP config copied",
                cx,
            ));

        mcp_card = mcp_card
            .child(
                gpui::div()
                    .flex()
                    .gap_6()
                    .w_full()
                    .min_w_0()
                    .child(clients_left)
                    .child(clients_right),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Local-only. Translation tools write the project cache. The server starts with Mima and stops when Mima quits; changing the port restarts it."),
            );
        mcp_card
    }
}
