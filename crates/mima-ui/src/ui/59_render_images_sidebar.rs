impl AppState {
    fn render_images_sidebar(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let mut out = gpui::div().flex().flex_col().flex_1().min_h_0().w_full();

        let header_title = if self.image_loading {
            "IMAGES · scanning…".to_string()
        } else {
            format!("IMAGES · {} files", self.image_count)
        };
        out = out.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child(header_title),
                )
                .child(
                    gpui::div()
                        .id("images-refresh")
                        .px_1()
                        .rounded_sm()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .hover(|s| {
                            s.bg(rgb(surface_alt()))
                                .text_color(rgb(text_primary()))
                        })
                        .on_click(cx.listener(
                            |state: &mut Self,
                             _ev: &gpui::ClickEvent,
                             _w,
                             cx| {
                                state.rescan_images(cx);
                            },
                        ))
                        .child("↻"),
                ),
        );

        if self.image_loading {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Scanning image files…"),
            );
            return out;
        }
        if self.image_rows.is_empty() {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No images found"),
            );
            return out;
        }

        let rows = std::sync::Arc::new(self.image_rows.clone());
        let weak = cx.entity().downgrade();
        let list = gpui::uniform_list(
                "image-tree-list",
                rows.len(),
                move |range, _w, cx: &mut App| {
                    let rows = rows.clone();
                    let weak = weak.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);
                    range
                        .map(|fi| {
                            let row = &rows[fi];
                            let selected = !row.is_dir
                                && state.selected_image.as_deref() == Some(row.path.as_str());
                            let expanded =
                                row.is_dir && state.image_expanded.contains(&row.path);
                            let (bg, tc) = if selected {
                                (rgb(surface_alt()), rgb(text_primary()))
                            } else {
                                (rgb(surface()), rgb(text_secondary()))
                            };
                            let display_name = display_image_name(&row.name);
                            let right = if row.is_dir {
                                row.count.to_string()
                            } else {
                                format_file_size(row.size)
                            };
                            let click_entity = weak.clone();
                            let path = row.path.clone();
                            let tip_path = row.path.clone();
                            let is_dir = row.is_dir;
                            gpui::div()
                                .id(("img-row", fi))
                                .flex()
                                .items_center()
                                .h(px(30.))
                                .w_full()
                                .min_w_0()
                                .px_2()
                                .gap_1()
                                .bg(bg)
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(
                                    move |_ev: &gpui::ClickEvent,
                                          w: &mut gpui::Window,
                                          cx: &mut App| {
                                        let _ = click_entity.update(
                                            cx,
                                            |state: &mut AppState,
                                             cx: &mut gpui::Context<AppState>| {
                                                if state.menu.is_some() {
                                                    return;
                                                }
                                                state.image_view_focus.focus(w);
                                                if is_dir {
                                                    state.toggle_image_dir(path.clone(), cx);
                                                } else {
                                                    state.select_image(path.clone(), cx);
                                                }
                                            },
                                        );
                                    },
                                )
                                .tooltip(move |_w, cx| {
                                    let text = tip_path.clone();
                                    cx.new(move |_| CheatTooltip { text }).into()
                                })
                                .child(
                                    gpui::div()
                                        .w(px(row.depth as f32 * 14.0))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    gpui::div()
                                        .w(px(12.))
                                        .flex()
                                        .justify_center()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(if row.is_dir {
                                            if expanded {
                                                "▾"
                                            } else {
                                                "▸"
                                            }
                                        } else {
                                            ""
                                        }),
                                )
                                .child(
                                    gpui::div()
                                        .w(px(18.))
                                        .flex()
                                        .justify_center()
                                        .child(if row.is_dir {
                                            gpui::div().text_sm().child("📁").into_any_element()
                                        } else {
                                            gpui::img("assets/svgs/image.svg@36")
                                                .w(px(18.))
                                                .h(px(18.))
                                                .into_any_element()
                                        }),
                                )
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .cjk_font_for(&display_name)
                                        .text_color(tc)
                                        .child(display_name),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(right),
                                )
                        })
                        .collect()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(self.image_scroll.clone());

        let mut wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
        if let Some(geom) = scrollbar_geom(&self.image_scroll) {
            wrap = wrap.child(scrollbar_overlay(
                geom,
                self.image_scroll.clone(),
                ScrollTarget::Images,
                cx.entity().downgrade(),
                self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Images),
            ));
        }
        out.child(wrap)
    }

}
