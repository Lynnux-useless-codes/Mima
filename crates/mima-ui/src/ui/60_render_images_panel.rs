impl AppState {
    fn render_images_panel(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let panel = gpui::div()
            .id("images-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();

        let selected = self.selected_image.clone();
        let header = self.render_images_panel_header(cx);
        let mut body = gpui::div().flex().flex_1().min_h_0().w_full();
        if self.image_loading {
            body = body.child(image_empty_state(
                "assets/svgs/image.svg@72",
                "Scanning images…",
                "Reading the game's img folder",
            ));
        } else if selected.is_none() {
            let subtitle = if self.image_count > 0 {
                format!("{} image files in this project", self.image_count)
            } else {
                "No images found under img/".to_string()
            };
            body = body.child(image_empty_state(
                "assets/svgs/image.svg@72",
                "Select an image to preview",
                &subtitle,
            ));
        } else {
            match self.image_preview.as_ref().map(|preview| &preview.state) {
                Some(ImagePreviewStatus::Loading) => {
                    body = body.child(image_empty_state("assets/svgs/image.svg@72", "Loading preview…", ""));
                }
                Some(ImagePreviewStatus::Error(err)) => {
                    body = body.child(image_empty_state(
                        "⚠",
                        "Couldn't preview this image",
                        err,
                    ));
                }
                Some(ImagePreviewStatus::Ready(info)) => {
                    body = body.child(self.render_image_preview_ready(&selected, info, cx));
                }
                None => {
                    body = body.child(image_empty_state(
                        "assets/svgs/image.svg@72",
                        "Select an image to preview",
                        "",
                    ));
                }
            }
        }
        panel.child(header).child(body)
    }
}

include!("images_panel/header.rs");
include!("images_panel/preview_overlay.rs");
include!("images_panel/preview_stage.rs");
include!("images_panel/ready.rs");
include!("images_panel/side_header.rs");
include!("images_panel/side_controls.rs");
include!("images_panel/side_areas.rs");
include!("images_panel/side_text.rs");
include!("images_panel/side_panel.rs");
