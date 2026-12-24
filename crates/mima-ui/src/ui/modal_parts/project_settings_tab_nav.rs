impl AppState {
    fn render_project_settings_tab_nav(
        cx: &mut gpui::Context<Self>,
        tab: ProjectSettingsTab,
    ) -> gpui::Stateful<gpui::Div> {
        let mut tab_nav = gpui::div()
            .id("project-settings-nav")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(170.))
            .flex_shrink_0();
        for (index, (tab_id, icon, label)) in [
            (ProjectSettingsTab::General, "▤", "General"),
            (ProjectSettingsTab::Translation, "⇄", "Translation"),
            (ProjectSettingsTab::Applied, "↺", "Applied files"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = tab == tab_id;
            tab_nav = tab_nav.child(
                gpui::div()
                    .id(("project-settings-tab", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(if selected { rgb(surface_alt()) } else { rgb(surface()) })
                    .border_1()
                    .border_color(if selected { rgb(border()) } else { rgb(surface()) })
                    .text_sm()
                    .font_weight(if selected {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        rgb(text_primary())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.project_settings.as_mut() {
                                draft.tab = tab_id;
                            }
                            cx.notify();
                        },
                    ))
                    .child(icon)
                    .child(label),
            );
        }
        tab_nav
    }
}
