impl AppState {
    fn render_image_preview_ready(
        &self,
        selected: &Option<String>,
        info: &ImagePreviewInfo,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
                    let rel_path = selected.as_ref().cloned().unwrap_or_default();
                    let regions = self.image_text.get(&rel_path).cloned().unwrap_or_default();
                    let include_masks =
                        self.image_include.get(&rel_path).cloned().unwrap_or_default();
                    let exclude_masks =
                        self.image_exclude.get(&rel_path).cloned().unwrap_or_default();
                    let loading_text = self.image_text_loading.contains(&rel_path);
                    let text_error = self.image_text_errors.get(&rel_path).cloned();
                    let has_result = self.image_text.contains_key(&rel_path);
                    let tool_color = match self.image_tool {
                        ImageTool::Box => accent(),
                        ImageTool::Include => green(),
                        ImageTool::Exclude => red(),
                    };

        let preview_area = self.render_image_preview_stage(
            info,
            &regions,
            &include_masks,
            &exclude_masks,
            tool_color,
            cx,
        );
        let side = self.render_image_side_panel(
            info,
            &rel_path,
            &regions,
            &include_masks,
            &exclude_masks,
            loading_text,
            has_result,
            text_error,
            cx,
        );

        gpui::div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .child(preview_area)
            .child(side)
            .into_any_element()
    }
}
