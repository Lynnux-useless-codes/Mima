impl AppState {
    fn render_project_settings_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (
            id,
            name,
            name_edit,
            source_override,
            target_override,
            style_override,
            translate_plugins,
            force_tyrano_replace,
            tab,
            name_focus,
        ) = {
            let draft = self.project_settings.as_ref()?;
            (
                draft.id.clone(),
                draft.name.clone(),
                draft.name_edit.clone(),
                draft.source_override.clone(),
                draft.target_override.clone(),
                draft.style_override.clone(),
                draft.translate_plugins,
                draft.force_tyrano_replace,
                draft.tab,
                draft.name_focus.clone(),
            )
        };
        let app_source = self.settings.source_lang.clone();
        let app_target = self.settings.target_lang.clone();
        let app_style = self.settings.style.clone();
        let entry = self.projects.iter().find(|p| p.id == id).cloned();
        let path = entry
            .as_ref()
            .map(|p| short_path(std::path::Path::new(&p.path)))
            .unwrap_or_else(|| "—".into());
        let engine = entry
            .as_ref()
            .map(|p| p.engine.clone())
            .unwrap_or_else(|| "—".into());

        let applied_files = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
            .map(|dir| mima_core::applied_files(&dir))
            .unwrap_or_default();
        let applied_plugins = applied_files
            .iter()
            .filter(|f| f.trim_start_matches("root:").starts_with("js/plugins"))
            .count();

        let source = source_override
            .clone()
            .unwrap_or_else(|| app_source.clone());
        let target = target_override
            .clone()
            .unwrap_or_else(|| app_target.clone());
        let name_focused = name_focus
            .as_ref()
            .map(|handle| handle.is_focused(&*w))
            .unwrap_or(false);

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 900.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let panel_h = 620.0_f32.min((win_h - 80.0).max(360.0));
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("project-settings-backdrop")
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
                    state.project_settings = None;
                    cx.notify();
                }),
            );

        let name_input = self.render_project_settings_name_input(
            cx,
            &name,
            &name_edit,
            name_focus,
            name_focused,
        );

        let tab_nav = Self::render_project_settings_tab_nav(cx, tab);

        let mut content = gpui::div()
            .id("project-settings-content")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll();

        if tab == ProjectSettingsTab::General {
            content = content.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("PROJECT"),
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
                                    .child("Name"),
                            )
                            .child(name_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Folder"),
                            )
                            .child(gpui::div().flex_1())
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(path),
                            ),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Engine"),
                            )
                            .child(gpui::div().flex_1())
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(engine),
                            ),
                    ),
            );
        } else if tab == ProjectSettingsTab::Translation {
            content = self.render_project_settings_translation_tab(
                content,
                cx,
                &source,
                &target,
                &app_source,
                &app_target,
                &app_style,
                style_override.as_deref(),
                translate_plugins,
                engine == "TyranoScript",
                force_tyrano_replace,
            );
        } else {
            content = self.render_project_settings_applied_tab(
                content,
                cx,
                &applied_files,
                applied_plugins,
            );
        }

        let mut panel = gpui::div()
            .id("project-settings-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .h(px(panel_h))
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
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Project settings"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child(entry.as_ref().map(|p| p.name.clone()).unwrap_or_default()),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .gap_5()
                    .flex_1()
                    .min_h_0()
                    .child(tab_nav)
                    .child(content),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("project-settings-cancel")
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
                                    state.project_settings = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("project-settings-save")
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
                                    state.save_project_settings(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );

        panel = panel.on_mouse_down(
            gpui::MouseButton::Left,
            |_ev: &gpui::MouseDownEvent, _w, _cx| {},
        );

        Some((backdrop, panel))
    }

}

include!("modal_parts/project_settings_controls.rs");
include!("modal_parts/project_settings_tab_nav.rs");
include!("modal_parts/project_settings_translation_tab.rs");
include!("modal_parts/project_settings_applied_tab.rs");
