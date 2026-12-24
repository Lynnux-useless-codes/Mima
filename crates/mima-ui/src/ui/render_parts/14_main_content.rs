impl AppState {
    fn render_main_content(
        &self,
        has_game: bool,
        translated: usize,
        total: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut content = gpui::div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_start()
            .px_8()
            .py_6()
            .w_full();

        if self.active_nav == NavPage::Glossary {
            content = content.child(self.render_glossary_view(cx));
        } else if self.active_nav == NavPage::Settings {
            content = content.child(self.render_settings_view(w, cx));
        } else if self.active_nav == NavPage::Analytics {
            content = content.child(self.render_analytics_page(w, cx));
        } else if self.active_nav == NavPage::SaveEditor {
            content = content.child(self.render_save_editor(w, cx));
        } else if self.active_nav == NavPage::Cheats {
            content = content.child(self.render_cheats_page(w, cx));
        } else if !has_game || self.show_projects {
            content = self.append_projects_dashboard(content, cx);
        } else {
            content = content.child(self.render_translation_header(translated, total, cx));
            content = content.child(self.render_translation_body(w, cx));
        }
        content
    }
}
