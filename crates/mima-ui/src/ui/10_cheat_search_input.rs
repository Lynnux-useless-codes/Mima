/// Search field in the Cheats sidebar game history.
fn cheat_search_input(
    value: &str,
    edit: &LineEditState,
    placeholder: &str,
    focus: &gpui::FocusHandle,
    focused: bool,
    cx: &mut gpui::Context<AppState>,
) -> gpui::Stateful<gpui::Div> {
    let focus_click = focus.clone();
    gpui::div()
        .id("cheat-game-search")
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(surface_alt()))
        .border_1()
        .border_color(if focused {
            rgb(accent())
        } else {
            rgb(border())
        })
        .text_sm()
        .overflow_hidden()
        .track_focus(focus)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(
                move |state: &mut AppState,
                      ev: &gpui::MouseDownEvent,
                      w: &mut gpui::Window,
                      cx| {
                    focus_click.focus(w);
                    let idx = line_edit_index_at_pos(
                        w,
                        &state.cheat_search,
                        &state.cheat_search_edit,
                        ev.position,
                        14.0,
                    );
                    line_edit_begin_click(
                        &mut state.cheat_search_edit,
                        idx,
                        ev.modifiers.shift,
                    );
                    cx.notify();
                },
            ),
        )
        .on_mouse_move(
            cx.listener(|state: &mut AppState, ev: &gpui::MouseMoveEvent, w, cx| {
                if !state.cheat_search_edit.dragging {
                    return;
                }
                if ev.pressed_button == Some(gpui::MouseButton::Left) {
                    let idx = line_edit_index_at_pos(
                        w,
                        &state.cheat_search,
                        &state.cheat_search_edit,
                        ev.position,
                        14.0,
                    );
                    state.cheat_search_edit.cursor = idx;
                } else {
                    line_edit_end_drag(&mut state.cheat_search_edit);
                }
                cx.notify();
            }),
        )
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(|state: &mut AppState, _ev, _w, cx| {
                if state.cheat_search_edit.dragging {
                    line_edit_end_drag(&mut state.cheat_search_edit);
                    cx.notify();
                }
            }),
        )
        .on_key_down(cx.listener(
            |state: &mut AppState, ev: &gpui::KeyDownEvent, _w, cx| {
                let action = line_edit_key(
                    &mut state.cheat_search,
                    &mut state.cheat_search_edit,
                    ev,
                    LineEditMode::Any,
                    cx,
                );
                if action == LineEditAction::Cancelled {
                    state.cheat_search.clear();
                    state.cheat_search_edit.reset("");
                }
                cx.notify();
            },
        ))
        .child(line_edit_canvas(
            value,
            edit,
            focused,
            placeholder,
            14.0,
            20.0,
            rgb(text_primary()),
        ))
}

fn cheat_row_action(
    id: gpui::SharedString,
    glyph: &'static str,
    tip: &'static str,
    color: u32,
    cx: &mut gpui::Context<AppState>,
    handler: impl Fn(&mut AppState, &mut gpui::Context<AppState>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let tip = tip.to_string();
    gpui::div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(20.))
        .h(px(20.))
        .flex_shrink_0()
        .rounded_sm()
        .text_xs()
        .text_color(rgb(color))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(border())))
        .on_click(cx.listener(
            move |state: &mut AppState, _ev: &gpui::ClickEvent, _w, cx| {
                cx.stop_propagation();
                handler(state, cx);
            },
        ))
        .tooltip(move |_w, cx| {
            let text = tip.clone();
            cx.new(move |_| CheatTooltip { text }).into()
        })
        .child(glyph)
}

/// Editable single-line field used by the image "Edit text manually" modal.
fn image_text_edit_field(
    id: &'static str,
    value: &str,
    edit: &LineEditState,
    focused: bool,
    active: bool,
    placeholder: &str,
    field: usize,
    focus: &gpui::FocusHandle,
    cx: &mut gpui::Context<AppState>,
) -> gpui::Stateful<gpui::Div> {
    let focus_click = focus.clone();
    gpui::div()
        .id(id)
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(surface_alt()))
        .border_1()
        .border_color(if focused && active {
            rgb(accent())
        } else {
            rgb(border())
        })
        .text_sm()
        .overflow_hidden()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(
                move |state: &mut AppState,
                      ev: &gpui::MouseDownEvent,
                      w: &mut gpui::Window,
                      cx| {
                    focus_click.focus(w);
                    let Some(draft) = state.image_text_edit.as_mut() else {
                        return;
                    };
                    draft.active_field = field;
                    let (text, edit_ref) = if field == 0 {
                        (&draft.source, &mut draft.source_edit)
                    } else {
                        (&draft.translation, &mut draft.translation_edit)
                    };
                    let idx = line_edit_index_at_pos(w, text, edit_ref, ev.position, 14.0);
                    line_edit_begin_click(edit_ref, idx, ev.modifiers.shift);
                    cx.notify();
                },
            ),
        )
        .child(line_edit_canvas(
            value,
            edit,
            focused && active,
            placeholder,
            14.0,
            20.0,
            rgb(text_primary()),
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsInputField {
    GamesPrefix,
    OpenCodeUrl,
    OpenCodePassword,
    ClaudeUrl,
    ClaudeApiKey,
}

impl SettingsInputField {
    fn id(self) -> &'static str {
        match self {
            SettingsInputField::GamesPrefix => "settings-games-prefix-input",
            SettingsInputField::OpenCodeUrl => "settings-opencode-url-input",
            SettingsInputField::OpenCodePassword => "settings-opencode-password-input",
            SettingsInputField::ClaudeUrl => "settings-claude-url-input",
            SettingsInputField::ClaudeApiKey => "settings-claude-api-key-input",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            SettingsInputField::GamesPrefix => "~/Games/Prefix/Mima/default",
            SettingsInputField::OpenCodeUrl => "auto (local OpenCode service)",
            SettingsInputField::OpenCodePassword => "auto from OpenCode service.json",
            SettingsInputField::ClaudeUrl => "https://api.anthropic.com",
            SettingsInputField::ClaudeApiKey => "sk-ant-…",
        }
    }
}

fn settings_field_ref(state: &AppState, field: SettingsInputField) -> (&str, &LineEditState) {
    match field {
        SettingsInputField::GamesPrefix => (&state.games_prefix_input, &state.games_prefix_edit),
        SettingsInputField::OpenCodeUrl => (&state.opencode_url_input, &state.opencode_url_edit),
        SettingsInputField::OpenCodePassword => (
            &state.opencode_password_input,
            &state.opencode_password_edit,
        ),
        SettingsInputField::ClaudeUrl => (&state.claude_url_input, &state.claude_url_edit),
        SettingsInputField::ClaudeApiKey => (&state.claude_api_key_input, &state.claude_api_key_edit),
    }
}

fn settings_field_mut<'a>(
    state: &'a mut AppState,
    field: SettingsInputField,
) -> (&'a mut String, &'a mut LineEditState) {
    match field {
        SettingsInputField::GamesPrefix => (&mut state.games_prefix_input, &mut state.games_prefix_edit),
        SettingsInputField::OpenCodeUrl => (&mut state.opencode_url_input, &mut state.opencode_url_edit),
        SettingsInputField::OpenCodePassword => (
            &mut state.opencode_password_input,
            &mut state.opencode_password_edit,
        ),
        SettingsInputField::ClaudeUrl => (&mut state.claude_url_input, &mut state.claude_url_edit),
        SettingsInputField::ClaudeApiKey => (
            &mut state.claude_api_key_input,
            &mut state.claude_api_key_edit,
        ),
    }
}

fn settings_field_saved(state: &AppState, field: SettingsInputField) -> String {
    match field {
        SettingsInputField::GamesPrefix => state.settings.games_prefix.clone(),
        SettingsInputField::OpenCodeUrl => state.settings.opencode_url.clone(),
        SettingsInputField::OpenCodePassword => state.settings.opencode_password.clone(),
        SettingsInputField::ClaudeUrl => state.settings.claude_url.clone(),
        SettingsInputField::ClaudeApiKey => state.settings.claude_api_key.clone(),
    }
}

fn settings_field_submit(state: &mut AppState, field: SettingsInputField, cx: &mut gpui::Context<AppState>) {
    match field {
        SettingsInputField::GamesPrefix => state.apply_games_prefix(cx),
        SettingsInputField::OpenCodeUrl | SettingsInputField::OpenCodePassword => {
            state.apply_opencode_settings(cx)
        }
        SettingsInputField::ClaudeUrl | SettingsInputField::ClaudeApiKey => {
            state.apply_claude_settings(cx)
        }
    }
}

