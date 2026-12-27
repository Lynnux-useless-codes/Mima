impl AppState {
    fn append_modal_layers(
        &mut self,
        mut root: gpui::Div,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        if let Some((backdrop, panel)) = self.render_new_project_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_project_settings_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_area_rename_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_glossary_edit_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_image_text_edit_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_text_style_modal(w, cx) {
            let mut layer = gpui::div()
                .id("modal-layer")
                .occlude()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w_full()
                .h_full()
                .child(backdrop)
                .child(panel);
            if self.rotation_slider_dragging {
                layer = layer.child(self.render_rotation_drag_layer(cx));
            }
            root = root.child(
                gpui::deferred(layer).with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_browser_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_switch_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(100),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_fields_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(105),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_field_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(105),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_add_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(110),
            );
        }
        if let Some((backdrop, panel)) = self.render_save_note_modal(w, cx) {
            root = root.child(
                gpui::deferred(
                    gpui::div()
                        .id("modal-layer")
                        .occlude()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
                        .child(backdrop)
                        .child(panel),
                )
                .with_priority(110),
            );
        }

        root
    }
}
