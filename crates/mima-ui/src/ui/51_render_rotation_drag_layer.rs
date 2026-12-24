impl AppState {
    fn render_rotation_drag_layer(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let bounds_cell = self.rotation_track_bounds.clone();
        gpui::div()
            .id("rotation-drag-layer")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|_state: &mut Self, _ev, _w, _cx| {}),
            )
            .on_mouse_move(cx.listener(
                move |state: &mut Self, ev: &gpui::MouseMoveEvent, _w, cx| {
                    let Some(bounds) = bounds_cell.get() else {
                        return;
                    };
                    let left: f32 = bounds.origin.x.into();
                    let width: f32 = bounds.size.width.into();
                    let x: f32 = ev.position.x.into();
                    let value = rotation_from_slider_x(x, left, width);
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.rotation = format_rotation_degrees(value);
                        draft.rotation_auto = false;
                    }
                    cx.notify();
                },
            ))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            )
    }

}
