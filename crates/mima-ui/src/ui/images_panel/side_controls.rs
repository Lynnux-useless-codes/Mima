impl AppState {
    fn render_image_side_controls(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> (gpui::Div, gpui::Div) {
                    let mut tool_row = gpui::div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(border()));
                    for (idx, (tool, label, color)) in [
                        (ImageTool::Box, "Box", accent()),
                        (ImageTool::Include, "✓ Check", green()),
                        (ImageTool::Exclude, "✕ Hide", red()),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let active = self.image_tool == tool;
                        tool_row = tool_row.child(
                            gpui::div()
                                .id(("image-tool", idx))
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(if active {
                                    rgb(color)
                                } else {
                                    rgb(border())
                                })
                                .bg(if active {
                                    rgb(surface_alt())
                                } else {
                                    rgb(surface())
                                })
                                .text_xs()
                                .font_weight(if active {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    rgb(color)
                                } else {
                                    rgb(text_secondary())
                                })
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(cx.listener(
                                    move |state: &mut Self,
                                          _ev: &gpui::ClickEvent,
                                          _w,
                                          cx| {
                                        state.image_tool = tool;
                                        state.image_box_drag = None;
                                        cx.notify();
                                    },
                                ))
                                .child(label),
                        );
                    }

                    let ai_view_checked = self.image_show_ai_view;
                    let checkerboard_checked = self.image_show_checkerboard;
                    let view_controls = gpui::div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(rgb(border()))
                            .child(
                                gpui::div()
                                    .id("ai-view-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.image_show_ai_view =
                                                !state.image_show_ai_view;
                                            if state.image_show_ai_view {
                                                state.refresh_ai_preview();
                                            } else {
                                                state.image_ai_preview_path = None;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(16.))
                                            .h(px(16.))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if ai_view_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(border())
                                            })
                                            .bg(if ai_view_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(surface())
                                            })
                                            .text_xs()
                                            .text_color(rgb(cta_text()))
                                            .child(if ai_view_checked { "✓" } else { "" }),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(if ai_view_checked {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_secondary())
                                            })
                                            .child("Show AI view (blocked areas hidden)"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .id("checkerboard-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(cx.listener(
                                        |state: &mut Self,
                                         _ev: &gpui::ClickEvent,
                                         _w,
                                         cx| {
                                            state.image_show_checkerboard =
                                                !state.image_show_checkerboard;
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(16.))
                                            .h(px(16.))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if checkerboard_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(border())
                                            })
                                            .bg(if checkerboard_checked {
                                                rgb(accent())
                                            } else {
                                                rgb(surface())
                                            })
                                            .text_xs()
                                            .text_color(rgb(cta_text()))
                                            .child(if checkerboard_checked {
                                                "✓"
                                            } else {
                                                ""
                                            }),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(if checkerboard_checked {
                                                rgb(text_primary())
                                            } else {
                                                rgb(text_secondary())
                                            })
                                            .child("Checkerboard background"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child(format!(
                                                "Zoom {}% · scroll",
                                                (self.image_zoom * 100.0).round() as i32
                                            )),
                                    )
                                    .child(
                                        gpui::div()
                                            .id("image-zoom-reset")
                                            .px_2()
                                            .py_1()
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(rgb(border()))
                                            .bg(rgb(surface_alt()))
                                            .text_xs()
                                            .text_color(rgb(text_primary()))
                                            .hover(|s| s.bg(rgb(border())))
                                            .on_click(cx.listener(
                                                |state: &mut Self,
                                                 _ev: &gpui::ClickEvent,
                                                 _w,
                                                 cx| {
                                                    state.reset_image_view();
                                                    cx.notify();
                                                },
                                            ))
                                            .child("Reset"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Middle-drag or Alt-drag to pan"),
                            );
        (tool_row, view_controls)
    }
}
