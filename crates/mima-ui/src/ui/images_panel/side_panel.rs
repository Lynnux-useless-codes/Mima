impl AppState {
    fn render_image_side_panel(
        &self,
        info: &ImagePreviewInfo,
        rel_path: &str,
        regions: &[ImageTextRegion],
        include_masks: &[ImageMaskRegion],
        exclude_masks: &[ImageMaskRegion],
        loading_text: bool,
        has_result: bool,
        text_error: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let rel_path = rel_path.to_string();
                    let mut side = gpui::div()
                        .flex()
                        .flex_col()
                        .w(px(290.))
                        .flex_shrink_0()
                        .min_h_0()
                        .h_full()
                        .bg(rgb(surface()))
                        .border_l_1()
                        .border_color(rgb(border()));
        let side_header = self.render_image_side_header(
            &rel_path,
            regions,
            loading_text,
            has_result,
            cx,
        );
        side = side.child(side_header);
        let (tool_row, view_controls) = self.render_image_side_controls(cx);
        side = side.child(tool_row).child(view_controls);

                    let mut side_body = gpui::div()
                        .id("image-text-results")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll();
        for element in self.render_image_side_areas(
            info,
            &rel_path,
            include_masks,
            exclude_masks,
            cx,
        ) {
            side_body = side_body.child(element);
        }
        for element in self.render_image_side_text(
            info,
            &rel_path,
            regions,
            loading_text,
            has_result,
            text_error,
            cx,
        ) {
            side_body = side_body.child(element);
        }
        side = side.child(side_body);
                    let hint = match self.image_tool {
                        ImageTool::Box => {
                            if self.selected_ocr_item.is_some() && !regions.is_empty() {
                                Some("Drag on the image to redraw the selected box")
                            } else {
                                None
                            }
                        }
                        ImageTool::Include => {
                            Some("Drag on the image to mark an area to check")
                        }
                        ImageTool::Exclude => {
                            Some("Drag on the image to hide an area from the AI")
                        }
                    };
                    if let Some(hint) = hint {
                        side = side.child(
                            gpui::div()
                                .px_4()
                                .py_2()
                                .border_t_1()
                                .border_color(rgb(border()))
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child(hint),
                        );
                    }
        side
    }
}
