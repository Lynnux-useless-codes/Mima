impl AppState {
    fn render_cheats_sandbox_toggles(
        &self,
        online: bool,
        raw: bool,
        bwrap_available: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let can_sandbox = bwrap_available;
        let network_label = if !can_sandbox {
            if online {
                "Network: Online sandbox (disabled: Bubblewrap not found)"
            } else {
                "Network: Offline sandbox (disabled: Bubblewrap not found)"
            }
        } else if online {
            "Network: Online (sandbox allows network)"
        } else {
            "Network: Offline sandbox"
        };
        let mode_toggle_label = if raw {
            "Mode: Raw (no bubblewrap)"
        } else if !can_sandbox {
            "Mode: Bubblewrap sandbox (disabled: Bubblewrap not found)"
        } else {
            "Mode: Bubblewrap sandbox"
        };
        let mut children: Vec<gpui::AnyElement> = Vec::new();
        children.push(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .child(
                    gpui::div()
                        .id("cheats-online-toggle")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py(px(6.))
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(if online { accent() } else { border() }))
                        .text_xs()
                        .text_color(rgb(if can_sandbox {
                            text_secondary()
                        } else {
                            text_faint()
                        }))
                        .cursor_pointer()
                        .hover(move |s| {
                            if can_sandbox {
                                s.bg(rgb(border()))
                            } else {
                                s
                            }
                        })
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                if !can_sandbox {
                                    state.toast(
                                        ToastKind::Info,
                                        "Disabled: Bubblewrap not found — install bubblewrap to use sandboxed/offline launch.",
                                        cx,
                                    );
                                    return;
                                }
                                let value = !online;
                                state.update_selected_cheat_game(cx, |entry| {
                                    entry.online = value;
                                });
                            },
                        ))
                        .child(network_label),
                )
                .child(
                    gpui::div()
                        .id("cheats-raw-toggle")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py(px(6.))
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(if raw { accent() } else { border() }))
                        .text_xs()
                        .text_color(rgb(if raw || can_sandbox {
                            text_secondary()
                        } else {
                            text_faint()
                        }))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                if !can_sandbox {
                                    if !raw {
                                        state.update_selected_cheat_game(cx, |entry| {
                                            entry.raw = true;
                                        });
                                        state.toast(
                                            ToastKind::Info,
                                            "Bubblewrap not found — switched to Raw (no sandbox). Offline/sandbox launch is disabled.",
                                            cx,
                                        );
                                    }
                                    return;
                                }
                                let value = !raw;
                                state.update_selected_cheat_game(cx, |entry| {
                                    entry.raw = value;
                                });
                            },
                        ))
                        .child(mode_toggle_label),
                )
                .into_any_element()
        );
        if !bwrap_available {
            children.push(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .w_full()
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(if raw { text_faint() } else { yellow() }))
                            .child(
                                "Sandbox/offline launch disabled: Bubblewrap not found. Raw launch is available.",
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-open-system-check")
                            .px_2()
                            .py(px(4.))
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .text_color(rgb(accent()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.open_system_checks(cx);
                                },
                            ))
                            .child("Open System Check"),
                    )
                    .into_any_element()
            );
        }
        children
    }
}
