impl AppState {
    fn render_context_menu(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let menu = self.menu.clone()?;
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let total_w = 240.0
            + if menu.submenu_open { 304.0 + 4.0 } else { 0.0 };
        let menu_x = menu.x.min(win_w - total_w - 8.0).max(0.0);
        let menu_y = menu.y.min(win_h - 240.0).max(0.0);

        // One container holds the menu and its submenu so every click in
        // either panel is "inside" and cannot fall through to the rows.
        let mut container = gpui::div()
            .id("menu-container")
            .occlude()
            .absolute()
            .left(px(menu_x))
            .top(px(menu_y))
            .flex()
            .items_start()
            .gap_1()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .on_mouse_down_out(cx.listener(
                |state: &mut Self, _ev: &gpui::MouseDownEvent, _w, cx| {
                    state.menu = None;
                    cx.notify();
                },
            ));

        let mut panel = gpui::div()
            .id("context-menu")
            .w(px(240.))
            .flex()
            .flex_col()
            .py_1()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_md();

        match menu.target.clone() {
            MenuTarget::String(idx) => {
                panel = self.append_menu_string_items(panel, idx, cx);
            }
            MenuTarget::StringRange(a, b) => {
                panel = self.append_menu_string_range_items(panel, a, b, cx);
            }
            MenuTarget::File(file) => {
                panel = self.append_menu_file_items(panel, file, cx);
            }
            MenuTarget::TranslateButton => {
                panel = self.append_menu_translate_button_items(panel, cx);
            }
            MenuTarget::ImageArea {
                rel,
                include,
                index,
            } => {
                panel = self.append_menu_image_area_items(panel, rel, include, index, cx);
            }
            MenuTarget::ImageText { rel, index } => {
                panel = self.append_menu_image_text_items(panel, rel, index, cx);
            }
            MenuTarget::Project(i) => {
                panel = self.append_menu_project_items(panel, i, cx);
            }
            MenuTarget::SaveKey(key) => {
                panel = self.append_menu_save_key_items(panel, key, cx);
            }
        }

        let mut submenu_panel: Option<gpui::Stateful<gpui::Div>> = None;
        if menu.submenu_open {
            let indices: Option<Vec<usize>> = match &menu.target {
                MenuTarget::String(idx) => Some(vec![*idx]),
                MenuTarget::StringRange(a, b) => Some((*a..=*b).collect()),
                _ => None,
            };
            if let Some(indices) = indices {
                let indices = std::sync::Arc::new(indices);
                let mut sub = gpui::div()
                    .id("model-submenu")
                    .w(px(304.))
                    .flex()
                    .flex_col()
                    .py_1()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_md()
                    .child(
                        gpui::div()
                            .px_3()
                            .py_1()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("TRANSLATE WITH MODEL"),
                    );

                let default_label =
                    format!("Default · {}", self.settings.active_model());
                {
                    let inds = indices.clone();
                    sub = sub.child(menu_item(
                        ("submenu", 0),
                        &default_label,
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                let n = inds.len();
                                state.menu = None;
                                state.translate_indices(
                                    inds.as_ref().clone(),
                                    format!("{n} strings"),
                                    cx,
                                );
                                cx.notify();
                            },
                        ),
                    ));
                }
                for (mi, model) in self.models.iter().enumerate() {
                    let inds = indices.clone();
                    let model = model.id.clone();
                    let label = model.clone();
                    sub = sub.child(menu_item(
                        ("submenu", mi + 1),
                        &label,
                        true,
                        cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                let n = inds.len();
                                state.menu = None;
                                state.translate_indices_with(
                                    inds.as_ref().clone(),
                                    format!("{n} strings via {model}"),
                                    Some(model.clone()),
                                    cx,
                                );
                                cx.notify();
                            },
                        ),
                    ));
                }
                if self.models.is_empty() {
                    sub = sub.child(
                        gpui::div()
                            .px_3()
                            .py_2()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("No models loaded"),
                    );
                }
                submenu_panel = Some(sub);
            }
        }

        container = container.child(panel);
        if let Some(sub) = submenu_panel {
            container = container.child(sub);
        }
        Some(container)
    }
}
