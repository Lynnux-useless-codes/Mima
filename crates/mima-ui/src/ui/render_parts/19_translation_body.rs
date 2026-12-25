impl AppState {
    fn render_translation_body(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut body = gpui::div().flex().flex_1().min_h_0().w_full().gap_4();

        body = body.child(self.render_translation_sidebar(w, cx));

        if self.project_tab == ProjectTab::Images {
            body = body.child(self.render_images_panel(cx));
        } else if self.project_tab == ProjectTab::TextFiles {
            body = body.child(self.render_text_files_panel(cx));
        } else {
            let table_div = self.render_translation_table(cx);
            let mut right = gpui::div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .gap_3();
            if let Some(panel) = self.render_translation_edit_panel(cx) {
                right = right.child(panel);
            }
            right = right.child(table_div);
            body = body.child(right);
        }
        body
    }
}
