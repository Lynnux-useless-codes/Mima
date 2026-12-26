impl AppState {
    fn configure_image_viewer_keys(
        &self,
        mut root: gpui::Div,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        // Arrow Up/Down in the image viewer steps through the visible image
        // files in the sidebar (folders are skipped). Modal inputs keep their
        // own arrow-key handling because the modals guard is checked here.
        let image_viewer_active = self.active_nav == NavPage::Projects
            && !self.show_projects
            && self.table.is_some()
            && self.project_tab == ProjectTab::Images;
        let image_keys_blocked = self.menu.is_some()
            || self.new_project_dialog.is_some()
            || self.project_settings.is_some()
            || self.area_rename.is_some()
            || self.image_text_edit.is_some()
            || self.text_style_edit.is_some()
            || self.save_browser.is_some()
            || self.pending_save_load.is_some()
            || self.save_field_modal.is_some()
            || self.save_fields_modal.is_some()
            || self.save_note_edit.is_some()
            || self.save_add_modal.is_some()
            || self.editing.is_some();
        if image_viewer_active && !image_keys_blocked {
            root = root.on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let modifiers = &ev.keystroke.modifiers;
                    if modifiers.control
                        || modifiers.alt
                        || modifiers.platform
                        || modifiers.shift
                    {
                        return;
                    }
                    match ev.keystroke.key.as_str() {
                        "up" | "left" => state.step_selected_image(-1, cx),
                        "down" | "right" => state.step_selected_image(1, cx),
                        _ => return,
                    }
                    cx.notify();
                },
            ));
        }
        root
    }

    fn render_top_nav(
        &self,
        has_game: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        // ─── top nav bar ───
        let mut nav = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_2()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()));

        // brand
        nav = nav.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .w_5()
                        .h_5()
                        .bg(rgb(accent()))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(cta_text()))
                                .child("M"),
                        ),
                )
                .child(
                    gpui::div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_primary()))
                        .child("Mima"),
                ),
        );

        nav = nav.child(gpui::div().w_4());

        // nav items with icons
        let nav_items: Vec<(&str, Option<&'static str>, &str)> = vec![
            ("📂", Some("assets/svgs/projects-grid.svg"), "Projects"),
            ("💾", Some("assets/svgs/floppy-pencil.svg"), "Save Editor"),
            ("🎮", Some("assets/svgs/cheats.svg"), "Cheats"),
            ("📊", Some("assets/svgs/analythics.svg"), "Analytics"),
            ("⚙", Some("assets/svgs/settings.svg"), "Settings"),
        ];

        for (ni, (icon, icon_path, label)) in nav_items.iter().enumerate() {
            let page = match ni {
                0 => NavPage::Projects,
                1 => NavPage::SaveEditor,
                2 => NavPage::Cheats,
                3 => NavPage::Analytics,
                _ => NavPage::Settings,
            };
            let is_active = self.active_nav == page;
            let content: gpui::AnyElement = if let Some(path) = icon_path {
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        gpui::img(*path)
                            .w(px(26.))
                            .h(px(26.))
                            .flex_shrink_0(),
                    )
                    .child(*label)
                    .into_any_element()
            } else {
                gpui::div()
                    .child(format!("{icon} {label}"))
                    .into_any_element()
            };

            if is_active {
                nav = nav.child(
                    gpui::div()
                        .id(("nav", ni))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_1()
                        .bg(rgb(surface_alt()))
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_primary()))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.go_to(page, cx);
                                cx.notify();
                            },
                        ))
                        .child(content),
                );
            } else {
                nav = nav.child(
                    gpui::div()
                        .id(("nav", ni))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.go_to(page, cx);
                                cx.notify();
                            },
                        ))
                        .child(content),
                );
            }
        }

        nav = nav.child(gpui::div().flex_1());
        if has_game {
            let applied = self.translations_applied;
            nav = nav.child(
                gpui::div()
                    .id("apply-translations-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.apply_translations(cx);
                            cx.notify();
                        },
                    ))
                    .child("⤓ Apply translations"),
            );
            nav = nav.child(
                gpui::div()
                    .id("undo-translations-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(if applied {
                        text_primary()
                    } else {
                        text_faint()
                    }))
                    .hover(move |s| {
                        if applied {
                            s.bg(rgb(border()))
                        } else {
                            s
                        }
                    })
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.undo_translations(cx);
                            cx.notify();
                        },
                    ))
                    .child("↺ Undo translations"),
            );
        }
        if has_game {
            nav = nav.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .bg(rgb(surface_alt()))
                    .rounded_full()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child(self.engine_label.clone()),
            );
        }
        nav
    }
}
