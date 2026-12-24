/// Single-line input for Settings text fields.
fn settings_text_input(
    field: SettingsInputField,
    value: &str,
    edit: &LineEditState,
    focus: &gpui::FocusHandle,
    focused: bool,
    cx: &mut gpui::Context<AppState>,
) -> gpui::Stateful<gpui::Div> {
    let focus_click = focus.clone();
    gpui::div()
        .id(field.id())
        .flex()
        .items_center()
        .flex_1()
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
                    let idx = {
                        let (text, edit) = settings_field_ref(state, field);
                        line_edit_index_at_pos(w, text, edit, ev.position, 14.0)
                    };
                    let (_, edit) = settings_field_mut(state, field);
                    line_edit_begin_click(edit, idx, ev.modifiers.shift);
                    cx.notify();
                },
            ),
        )
        .on_mouse_move(
            cx.listener(move |state: &mut AppState, ev: &gpui::MouseMoveEvent, w, cx| {
                let dragging = settings_field_ref(state, field).1.dragging;
                if !dragging {
                    return;
                }
                if ev.pressed_button == Some(gpui::MouseButton::Left) {
                    let idx = {
                        let (text, edit) = settings_field_ref(state, field);
                        line_edit_index_at_pos(w, text, edit, ev.position, 14.0)
                    };
                    let (_, edit) = settings_field_mut(state, field);
                    edit.cursor = idx;
                } else {
                    let (_, edit) = settings_field_mut(state, field);
                    line_edit_end_drag(edit);
                }
                cx.notify();
            }),
        )
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(move |state: &mut AppState, _ev, _w, cx| {
                let (_, edit) = settings_field_mut(state, field);
                if edit.dragging {
                    line_edit_end_drag(edit);
                    cx.notify();
                }
            }),
        )
        .on_key_down(cx.listener(
            move |state: &mut AppState, ev: &gpui::KeyDownEvent, _w, cx| {
                let action = {
                    let (text, edit) = settings_field_mut(state, field);
                    line_edit_key(text, edit, ev, LineEditMode::Any, cx)
                };
                match action {
                    LineEditAction::Submitted => settings_field_submit(state, field, cx),
                    LineEditAction::Cancelled => {
                        let saved = settings_field_saved(state, field);
                        let (text, edit) = settings_field_mut(state, field);
                        *text = saved.clone();
                        edit.reset(&saved);
                        cx.notify();
                    }
                    _ => cx.notify(),
                }
            },
        ))
        .child(line_edit_canvas(
            value,
            edit,
            focused,
            field.placeholder(),
            14.0,
            20.0,
            rgb(text_primary()),
        ))
}

fn format_token_count(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn format_usd_amount(v: f64) -> String {
    if v <= 0.0 {
        "$0".into()
    } else if v < 0.01 {
        format!("${v:.4}")
    } else {
        format!("${v:.2}")
    }
}

fn format_reset_eta(ms: u64) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let utc = mima_core::format_unix_ms_utc(ms);
    if ms <= now_ms {
        return utc;
    }
    let secs = (ms - now_ms) / 1000;
    let eta = if secs >= 86400 {
        format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
    } else if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{}s", secs)
    };
    format!("in {eta} · {utc}")
}

fn is_vision_unsupported_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("does not support vision")
        || lower.contains("does not support image input")
        || (lower.contains("vision") && lower.contains("does not support"))
}

fn image_ai_error_toast(msg: &str) -> String {
    if is_vision_unsupported_message(msg) {
        "Current model doesn't have vision — choose a vision-capable model in Settings to read images.".into()
    } else {
        msg.to_string()
    }
}

fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_relative_ts(ts: u64) -> String {
    let now = mima_core::analytics::now_ms();
    if ts == 0 {
        return "—".into();
    }
    if ts > now {
        return mima_core::format_unix_ms_utc(ts);
    }
    let secs = (now - ts) / 1000;
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 30 * 86400 {
        format!("{}d ago", secs / 86400)
    } else {
        mima_core::format_unix_ms_utc(ts)
    }
}

fn analytics_provider_label(provider: &str) -> String {
    match provider {
        "ollama" => "Ollama".into(),
        "opencode" => "OpenCode".into(),
        "" => "Unknown".into(),
        other => other.to_string(),
    }
}

fn analytics_operation_label(operation: &str) -> String {
    match operation {
        "translate" => "Strings".into(),
        "image_text" => "Image text".into(),
        "ocr" => "Image OCR".into(),
        "image_apply" => "Image apply".into(),
        "save_explain" => "Save explanations".into(),
        "" => "Other".into(),
        other => other.to_string(),
    }
}

fn analytics_stat_card(
    title: &str,
    value: String,
    subtitle: String,
    color: gpui::Rgba,
) -> gpui::Div {
    gpui::div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .min_w(px(220.))
        .flex_1()
        .p(px(18.))
        .bg(rgb(surface()))
        .border_1()
        .border_color(rgb(border()))
        .rounded_lg()
        .child(
            gpui::div()
                .w(px(28.))
                .h(px(3.))
                .rounded_full()
                .bg(color),
        )
        .child(
            gpui::div()
                .text_xs()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(text_faint()))
                .child(title.to_string()),
        )
        .child(
            gpui::div()
                .text_2xl()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(color)
                .child(value),
        )
        .child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_secondary()))
                .child(subtitle),
        )
}

fn usage_meter_line(label: &str, meter: &mima_core::provider::UsageMeter) -> gpui::Div {
    let color = if meter.limited || meter.percent >= 90.0 {
        rgb(red())
    } else if meter.percent >= 70.0 {
        rgb(yellow())
    } else {
        rgb(green())
    };
    let reset = meter
        .resets_at_ms
        .map(|ms| format!(" · resets {}", format_reset_eta(ms)))
        .unwrap_or_default();
    gpui::div()
        .flex()
        .items_center()
        .gap_2()
        .child(gpui::div().w_2().h_2().rounded_full().bg(color))
        .child(
            gpui::div()
                .w(px(92.))
                .text_sm()
                .text_color(rgb(text_secondary()))
                .child(label.to_string()),
        )
        .child(
            gpui::div()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(color)
                .child(format!(
                    "{:.0}% left ({:.0}% used){}",
                    meter.percent_left(),
                    meter.percent,
                    reset
                )),
        )
}

impl EditState {
    fn new(idx: usize, buffer: String, cursor: usize) -> Self {
        Self {
            idx,
            buffer,
            cursor,
            undo: Vec::new(),
            redo: Vec::new(),
            anchor: None,
            dragging: false,
        }
    }
}

/// Ordered selection range (start, end) in char indices, if any.
fn selection_range(edit: &EditState) -> Option<(usize, usize)> {
    let anchor = edit.anchor?;
    if anchor == edit.cursor {
        None
    } else {
        Some((anchor.min(edit.cursor), anchor.max(edit.cursor)))
    }
}

