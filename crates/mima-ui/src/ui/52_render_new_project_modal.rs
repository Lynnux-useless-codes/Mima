impl AppState {
    fn render_new_project_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (name, path, source, target, style, name_focus) = {
            let draft = self.new_project_dialog.as_ref()?;
            (
                draft.name.clone(),
                draft.path.clone(),
                draft.source_lang.clone(),
                draft.target_lang.clone(),
                draft.style.clone(),
                draft.name_focus.clone(),
            )
        };

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 680.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - 720.0) / 2.0);
        let name_focused = name_focus.is_focused(&*w);

        let backdrop = gpui::div()
            .id("new-project-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.new_project_dialog = None;
                    cx.notify();
                }),
            );

        let name_input = gpui::div()
            .id("new-project-name")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if name_focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if name.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.new_project_dialog = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.create_new_project(cx);
                        return;
                    }
                    if ctrl && key == "v" {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        if let Some(draft) = state.new_project_dialog.as_mut() {
                            for c in text.chars() {
                                if !c.is_control() {
                                    draft.name.push(c);
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        if key == "backspace" {
                            draft.name.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if !c.is_control() {
                                        draft.name.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        draft.name_focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .track_focus(&name_focus)
            .child(if name.is_empty() {
                "Project name".to_string()
            } else {
                name.clone()
            });

        let folder_text = path
            .as_ref()
            .map(|p| short_path(p))
            .unwrap_or_else(|| "No folder selected".into());

        let source_row = self.new_project_lang_row(source.as_str(), false, cx);

        let target_row = self.new_project_lang_row(target.as_str(), true, cx);

        let style_row = self.new_project_style_row(style.as_str(), cx);

        let mut panel = gpui::div()
            .id("new-project-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .max_h(px((win_h - 80.0).max(320.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("New project"),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Choose a folder and the defaults used for this game."),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Project name"),
                    )
                    .child(name_input),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Game folder"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .px_3()
                                    .py_2()
                                    .bg(rgb(surface_alt()))
                                    .border_1()
                                    .border_color(rgb(border()))
                                    .rounded_md()
                                    .text_sm()
                                    .text_color(rgb(if path.is_some() {
                                        text_primary()
                                    } else {
                                        text_faint()
                                    }))
                                    .child(folder_text),
                            )
                            .child(
                                gpui::div()
                                    .id("new-project-folder")
                                    .px_3()
                                    .py_2()
                                    .bg(rgb(surface_alt()))
                                    .rounded_md()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(accent()))
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.pick_new_project_folder(cx);
                                        },
                                    ))
                                    .child("Choose folder…"),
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
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Source language"),
                    )
                    .child(source_row),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Target language"),
                    )
                    .child(target_row),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Style"),
                    )
                    .child(style_row)
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Default uses the app's style setting. You can change this per project later."),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("new-project-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.new_project_dialog = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("new-project-create")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.create_new_project(cx);
                                },
                            ))
                            .child("Create project"),
                    ),
            );

        // Keep the backdrop under the panel; clicking the panel must not close.
        panel = panel.on_mouse_down(
            gpui::MouseButton::Left,
            |_ev: &gpui::MouseDownEvent, _w, _cx| {},
        );

        Some((backdrop, panel))
    }

}

include!("save_modal_parts/new_project_choice_rows.rs");
