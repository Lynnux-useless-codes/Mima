impl AppState {
    fn render_project_settings_name_input(
        &self,
        cx: &mut gpui::Context<Self>,
        name: String,
        name_focus: Option<gpui::FocusHandle>,
        name_focused: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let mut name_input = gpui::div()
            .id("project-settings-name")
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
            .text_color(rgb(text_primary()))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.project_settings = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.save_project_settings(cx);
                        return;
                    }
                    if let Some(draft) = state.project_settings.as_mut() {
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
                    if let Some(draft) = state.project_settings.as_mut() {
                        if draft.name_focus.is_none() {
                            draft.name_focus = Some(cx.focus_handle());
                        }
                        if let Some(handle) = &draft.name_focus {
                            handle.focus(w);
                        }
                    }
                    cx.notify();
                }),
            )
            .child(name.clone());
        if let Some(handle) = &name_focus {
            name_input = name_input.track_focus(handle);
        }
        name_input
    }
}
