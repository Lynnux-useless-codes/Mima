impl gpui::Render for AppState {
    fn render(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let sim = std::env::var("MIMA_SIM_FILES").is_ok();
        if sim {
            eprintln!("[mima] render enter {:?}", self.selected_file);
        }
        let has_game = self.table.is_some();
        let translated = self
            .table
            .as_ref()
            .map(|t| t.strings.iter().filter(|s| !s.translation.as_deref().unwrap_or("").is_empty()).count())
            .unwrap_or(0);
        let total = self.table.as_ref().map(|t| t.strings.len()).unwrap_or(0);

        let image_view_focus = self.image_view_focus.clone();
        let mut root = gpui::div()
            .track_focus(&image_view_focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(canvas()));

        root = self.configure_image_viewer_keys(root, cx);
        root = root.child(self.render_top_nav(has_game, cx));
        root = root.child(self.render_main_content(has_game, translated, total, w, cx));
        root = root.child(self.render_status_bar());
        root = root.child(self.render_footer_badges(cx));

        if let Some(container) = self.render_context_menu(w, cx) {
            root = root.child(container);
        }
        if let Some(toast) = self.render_toast(w, cx) {
            root = root.child(toast);
        }

        if let Some(layer) = self.render_scroll_drag_catcher(cx) {
            root = root.child(layer);
        }
        if let Some(layer) = self.render_image_box_drag_catcher(cx) {
            root = root.child(layer);
        }
        if let Some(layer) = self.render_image_pan_drag_catcher(cx) {
            root = root.child(layer);
        }

        root = self.append_modal_layers(root, w, cx);

        if sim {
            eprintln!("[mima] render exit {:?}", self.selected_file);
        }

        root
    }
}

include!("render_parts/01_nav.rs");
include!("render_parts/02_glossary.rs");
include!("render_parts/03_settings_shell.rs");
include!("render_parts/04_settings_ai.rs");
include!("render_parts/05_settings_ai_opencode.rs");
include!("render_parts/06_settings_ai_claude.rs");
include!("render_parts/07_settings_ai_models.rs");
include!("render_parts/08_settings_translation.rs");
include!("render_parts/09_settings_theme.rs");
include!("render_parts/10_settings_storage.rs");
include!("render_parts/11_settings_games.rs");
include!("render_parts/12_settings_mcp.rs");
include!("render_parts/13_settings_checks.rs");
include!("render_parts/14_main_content.rs");
include!("render_parts/15_projects_dashboard.rs");
include!("render_parts/16_projects_grid.rs");
include!("render_parts/17_translation_header.rs");
include!("render_parts/18_translation_actions.rs");
include!("render_parts/19_translation_body.rs");
include!("render_parts/20_translation_sidebar.rs");
include!("render_parts/21_translation_search_box.rs");
include!("render_parts/22_translation_table.rs");
include!("render_parts/23_translation_edit_canvas.rs");
include!("render_parts/24_translation_edit_panel.rs");
include!("render_parts/25_translation_edit_key.rs");
include!("render_parts/26_context_menu.rs");
include!("render_parts/27_context_menu_string.rs");
include!("render_parts/28_context_menu_file.rs");
include!("render_parts/29_context_menu_image.rs");
include!("render_parts/30_context_menu_project.rs");
include!("render_parts/31_toast.rs");
include!("render_parts/32_drag_layers.rs");
include!("render_parts/33_status_footer.rs");
include!("render_parts/34_modal_layers.rs");
