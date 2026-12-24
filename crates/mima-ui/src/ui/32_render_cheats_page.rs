impl AppState {
    /// Cheats page: sidebar with Add game + search + remembered game history,
    /// main panel with detected engine, installable cheats, and a Save Editor
    /// hop when the game folder contains a save file.
    fn render_cheats_page(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut page = gpui::div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .h_full()
            .min_h_0();

        page = page.child(
            gpui::div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(
                            gpui::div()
                                .w(px(36.))
                                .h(px(36.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_lg()
                                .bg(rgb(surface_alt()))
                                .child(
                                    gpui::img("assets/svgs/cheats.svg@28")
                                        .w(px(26.))
                                        .h(px(26.)),
                                ),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .min_w_0()
                                .child(
                                    gpui::div()
                                        .text_2xl()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_primary()))
                                        .child("Cheats"),
                                )
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .text_color(rgb(text_secondary()))
                                        .child("Add a game folder, see which engine Mima detects, and install reversible engine cheats. If the folder contains a save file, jump straight to the Save Editor."),
                                ),
                        ),
                ),
        );
        // ── Sidebar: Add game, search, game history ──
        let sidebar = self.render_cheats_sidebar(w, cx);

        // ── Main panel ──
        let main = self.render_cheats_main_panel(cx);

        page = page.child(
            gpui::div()
                .flex()
                .gap_4()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(sidebar)
                .child(main),
        );
        page
    }
}

include!("cheats_page/sidebar.rs");
include!("cheats_page/game_row.rs");
include!("cheats_page/main_panel.rs");
include!("cheats_page/game_header.rs");
include!("cheats_page/launch_card.rs");
include!("cheats_page/launch_report.rs");
include!("cheats_page/launch_options.rs");
include!("cheats_page/launch_exe_selector.rs");
include!("cheats_page/launch_locale_selector.rs");
include!("cheats_page/launch_prefix_selector.rs");
include!("cheats_page/launch_sandbox_toggles.rs");
include!("cheats_page/launch_bwrap_options.rs");
include!("cheats_page/installable_cheats.rs");
