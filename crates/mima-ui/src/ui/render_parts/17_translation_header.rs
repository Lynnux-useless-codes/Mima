impl AppState {
    fn render_translation_header(
        &self,
        translated: usize,
        total: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let game_name = self
            .current_project_entry()
            .map(|p| p.name.clone())
            .or_else(|| {
                self.game_path.as_ref().and_then(|p| {
                    PathBuf::from(p)
                        .parent()
                        .and_then(|pp| pp.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                })
            })
            .unwrap_or_else(|| "Project".into());

        let mut header = gpui::div()
            .flex()
            .items_center()
            .w_full()
            .mb_4()
            // leave the project → back to the projects list
            .child(
                gpui::div()
                    .id("back-projects-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .mr_4()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.show_projects = true;
                            cx.notify();
                        },
                    ))
                    .child("← All projects"),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        {
                            let mut title_row = gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    gpui::div()
                                        .max_w(px(640.))
                                        .text_2xl()
                                        .cjk_font_for(&game_name)
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_primary()))
                                        .truncate()
                                        .child(game_name),
                                );
                            if let Some(enc) = self.encryption.as_deref() {
                                title_row = title_row.child(encryption_badge(&format!(
                                    "Encrypted · {enc}"
                                )));
                            }
                            title_row
                        },
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .px_2()
                                    .py_0()
                                    .bg(rgb(surface_alt()))
                                    .rounded_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child(if self.engine_label.contains("MZ") { "MZ" } else if self.engine_label.contains("MV") { "MV" } else { "—" }),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .px_2()
                                    .py_0()
                                    .bg(rgb(surface_alt()))
                                    .rounded_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child(lang_code(&self.effective_target_lang())),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_faint()))
                                    .child(format!("{translated} / {total} strings translated")),
                            ),
                    ),
            );

        header = header.child(gpui::div().flex_1());

        header = header.child(
            gpui::div()
                .id("glossary-btn")
                .flex()
                .items_center()
                .gap_2()
                .mr_2()
                .h(px(36.))
                .px_3()
                .bg(rgb(surface_alt()))
                .rounded_md()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(text_primary()))
                .hover(|s| s.bg(rgb(border())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.active_nav = NavPage::Glossary;
                        cx.notify();
                    },
                ))
                .child(
                    gpui::img("assets/svgs/glossary.svg@20")
                        .w(px(18.))
                        .h(px(18.)),
                )
                .child(format!("Glossary · {}", self.glossary.entries.len())),
        );

        let suspect_count = self.pronoun_suspect_count();
        let review_running = self.pronoun_review_running;
        header = header.child(
            gpui::div()
                .id("pronoun-review-btn")
                .flex()
                .items_center()
                .gap_2()
                .mr_2()
                .h(px(36.))
                .px_3()
                .bg(rgb(surface_alt()))
                .rounded_md()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if review_running {
                    rgb(text_faint())
                } else if suspect_count > 0 {
                    rgb(yellow())
                } else {
                    rgb(text_primary())
                })
                .hover(|s| s.bg(rgb(border())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.review_pronoun_suspects(cx);
                    },
                ))
                .child(if review_running {
                    "Reviewing pronouns…".to_string()
                } else if suspect_count > 0 {
                    format!("Pronoun QA · {suspect_count}")
                } else {
                    "Pronoun QA".to_string()
                }),
        );

        header = header.child(
            gpui::div()
                .id("project-settings-btn")
                .flex()
                .items_center()
                .justify_center()
                .mr_2()
                .w(px(36.))
                .h(px(36.))
                .bg(rgb(surface_alt()))
                .rounded_md()
                .hover(|s| s.bg(rgb(border())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                        state.open_project_settings(w, cx);
                    },
                ))
                .child(
                    gpui::img("assets/svgs/settings.svg@20")
                        .w(px(20.))
                        .h(px(20.)),
                ),
        );

        header = self.append_translation_header_actions(header, cx);
        header
    }
}
