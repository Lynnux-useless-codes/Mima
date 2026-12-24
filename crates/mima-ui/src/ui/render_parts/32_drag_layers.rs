impl AppState {
    fn render_scroll_drag_catcher(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        if self.scroll_drag.is_none() {
            return None;
        }
        let move_weak = cx.entity().downgrade();
        let up_weak = cx.entity().downgrade();
        let up_out_weak = cx.entity().downgrade();
        Some(
        gpui::div()
            .id("scroll-drag-layer")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_move(
                move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                    let Some(entity) = move_weak.upgrade() else {
                        return;
                    };
                    let y: f32 = ev.position.y.into();
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            let Some(d) = state.scroll_drag else {
                                return;
                            };
                            let pos = (d.start_pos
                                + (y - d.start_y) * (d.max / d.travel.max(1.0)))
                            .clamp(0.0, d.max);
                            let handle = match d.target {
                                ScrollTarget::Table => state.table_scroll.clone(),
                                ScrollTarget::Files => state.files_scroll.clone(),
                                ScrollTarget::Images => state.image_scroll.clone(),
                                ScrollTarget::CheatLocale => {
                                    state.cheat_locale_scroll.clone()
                                }
                                ScrollTarget::Models => state.models_scroll.clone(),
                            };
                            handle.0.borrow().base_handle.set_offset(
                                gpui::Point::new(px(0.), px(-pos)),
                            );
                            cx.notify();
                        },
                    );
                },
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    let Some(entity) = up_weak.upgrade() else {
                        return;
                    };
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            state.scroll_drag = None;
                            cx.notify();
                        },
                    );
                },
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    let Some(entity) = up_out_weak.upgrade() else {
                        return;
                    };
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            state.scroll_drag = None;
                            cx.notify();
                        },
                    );
                },
            )
        )
    }

    fn render_image_box_drag_catcher(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        if self.image_box_drag.is_none() {
            return None;
        }
        let move_weak = cx.entity().downgrade();
        let move_bounds = self.image_frame_bounds.clone();
        let up_weak = cx.entity().downgrade();
        let out_weak = cx.entity().downgrade();
        Some(
        gpui::div()
            .id("image-box-drag-layer")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_move(
                move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                    let Some(bounds) = move_bounds.get() else {
                        return;
                    };
                    let bw: f32 = bounds.size.width.into();
                    let bh: f32 = bounds.size.height.into();
                    if bw <= 0.0 || bh <= 0.0 {
                        return;
                    }
                    let origin_x: f32 = bounds.origin.x.into();
                    let origin_y: f32 = bounds.origin.y.into();
                    let px_x: f32 = ev.position.x.into();
                    let px_y: f32 = ev.position.y.into();
                    let nx =
                        ((px_x - origin_x) / bw * 1000.0).clamp(0.0, 1000.0);
                    let ny =
                        ((px_y - origin_y) / bh * 1000.0).clamp(0.0, 1000.0);
                    let _ = move_weak.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            if let Some(drag) = state.image_box_drag.as_mut() {
                                drag.cur_x = nx;
                                drag.cur_y = ny;
                                cx.notify();
                            }
                        },
                    );
                },
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    let Some(entity) = up_weak.upgrade() else {
                        return;
                    };
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            state.finish_image_box_drag(cx);
                        },
                    );
                },
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    let Some(entity) = out_weak.upgrade() else {
                        return;
                    };
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            state.image_box_drag = None;
                            cx.notify();
                        },
                    );
                },
            )
        )
    }

    fn render_image_pan_drag_catcher(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        if self.image_pan_drag.is_none() {
            return None;
        }
        let move_weak = cx.entity().downgrade();
        let up_weak = cx.entity().downgrade();
        let up_mid_weak = cx.entity().downgrade();
        let out_weak = cx.entity().downgrade();
        let out_mid_weak = cx.entity().downgrade();
        Some(
        gpui::div()
            .id("image-pan-drag-layer")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_down(
                gpui::MouseButton::Middle,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_move(
                move |ev: &gpui::MouseMoveEvent, _w, cx: &mut gpui::App| {
                    let px_x: f32 = ev.position.x.into();
                    let py_y: f32 = ev.position.y.into();
                    let Some(entity) = move_weak.upgrade() else {
                        return;
                    };
                    let _ = entity.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            if let Some(drag) = state.image_pan_drag {
                                state.image_pan.0 =
                                    drag.start_pan_x + (px_x - drag.start_x);
                                state.image_pan.1 =
                                    drag.start_pan_y + (py_y - drag.start_y);
                                state.clamp_image_pan();
                                cx.notify();
                            }
                        },
                    );
                },
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    if let Some(entity) = up_weak.upgrade() {
                        let _ = entity.update(
                            cx,
                            |state: &mut AppState,
                             cx: &mut gpui::Context<AppState>| {
                                state.image_pan_drag = None;
                                cx.notify();
                            },
                        );
                    }
                },
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    if let Some(entity) = up_mid_weak.upgrade() {
                        let _ = entity.update(
                            cx,
                            |state: &mut AppState,
                             cx: &mut gpui::Context<AppState>| {
                                state.image_pan_drag = None;
                                cx.notify();
                            },
                        );
                    }
                },
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    if let Some(entity) = out_weak.upgrade() {
                        let _ = entity.update(
                            cx,
                            |state: &mut AppState,
                             cx: &mut gpui::Context<AppState>| {
                                state.image_pan_drag = None;
                                cx.notify();
                            },
                        );
                    }
                },
            )
            .on_mouse_up_out(
                gpui::MouseButton::Middle,
                move |_ev: &gpui::MouseUpEvent, _w, cx: &mut gpui::App| {
                    if let Some(entity) = out_mid_weak.upgrade() {
                        let _ = entity.update(
                            cx,
                            |state: &mut AppState,
                             cx: &mut gpui::Context<AppState>| {
                                state.image_pan_drag = None;
                                cx.notify();
                            },
                        );
                    }
                },
            )
        )
    }
}
