impl AppState {
    fn render_toast(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Div> {
        let t = self.toast.clone()?;
        let color = match t.kind {
            ToastKind::Error => rgb(red()),
            ToastKind::Info => rgb(accent()),
        };
        let toast_win_w: f32 = w.bounds().size.width.into();
        let toast_w = (toast_win_w - 120.0).clamp(280.0, 760.0);
        let text_area_w = (toast_w - 44.0).max(80.0);
        let font_size = gpui::rems(0.875).to_pixels(w.rem_size());
        let mut text_style = w.text_style();
        text_style.font_size = font_size.into();
        let text_run = text_style.to_run(t.message.len());
        let text_width: f32 = w
            .text_system()
            .layout_line(&t.message, font_size, &[text_run], None)
            .width
            .into();
        let overflow = (text_width - text_area_w).max(0.0);
        let toast_text: gpui::AnyElement = if overflow > 0.5 {
            let pause_start = 1.2f32;
            let pause_end = 1.2f32;
            let speed = 42.0f32;
            let travel = overflow / speed;
            let cycle_secs = (pause_start + travel + pause_end).max(2.5);
            let start_frac = pause_start / cycle_secs;
            let end_frac = (pause_start + travel) / cycle_secs;
            let move_frac = (end_frac - start_frac).max(f32::EPSILON);
            let animation =
                gpui::Animation::new(std::time::Duration::from_secs_f32(cycle_secs))
                    .repeat()
                    .with_easing(move |delta| {
                        if delta <= start_frac {
                            0.0
                        } else if delta >= end_frac {
                            1.0
                        } else {
                            ((delta - start_frac) / move_frac).clamp(0.0, 1.0)
                        }
                    });
            gpui::div()
                .relative()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    gpui::div()
                        .relative()
                        .whitespace_nowrap()
                        .text_sm()
                        .text_color(rgb(text_primary()))
                        .child(t.message.clone())
                        .with_animation(
                            ("toast-scroll", t.id),
                            animation,
                            move |el, progress| el.left(px(-overflow * progress)),
                        ),
                )
                .into_any_element()
        } else {
            gpui::div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    gpui::div()
                        .whitespace_nowrap()
                        .text_sm()
                        .text_color(rgb(text_primary()))
                        .child(t.message.clone()),
                )
                .into_any_element()
        };
        Some(
        gpui::div()
            .absolute()
            .top(px(54.))
            .left(px((toast_win_w - toast_w) / 2.0))
            .w(px(toast_w))
            .flex()
            .child(
                gpui::div()
                    .id("toast")
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .px_4()
                    .py_2()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(color)
                    .rounded_md()
                    .on_click(cx.listener(
                        |state: &mut Self,
                         _ev: &gpui::ClickEvent,
                         _w,
                         cx| {
                            state.toast = None;
                            cx.notify();
                        },
                    ))
                    .child(gpui::div().w_1().h_4().bg(color).rounded_sm())
                    .child(toast_text),
            )
        )
    }
}
