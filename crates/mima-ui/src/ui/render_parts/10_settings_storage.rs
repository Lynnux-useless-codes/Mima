impl AppState {
    fn render_settings_storage_card(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let storage_card = gpui::div()
            .id("storage-card")
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(960.))
            .flex_shrink_0()
            .px_4()
            .py_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child("FILES & LOCATIONS"),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Cache location"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_wrap()
                            .child({
                                let selected =
                                    self.cache_target() == CacheLocation::Config;
                                gpui::div()
                                    .id("cache-location-config")
                                    .px_3()
                                    .py_1()
                                    .rounded_sm()
                                    .text_sm()
                                    .bg(if selected {
                                        rgb(accent())
                                    } else {
                                        rgb(surface_alt())
                                    })
                                    .text_color(if selected {
                                        rgb(cta_text())
                                    } else {
                                        rgb(text_secondary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.set_cache_location(
                                                CacheLocation::Config,
                                                cx,
                                            );
                                        },
                                    ))
                                    .child("App config")
                            })
                            .child({
                                let selected =
                                    self.cache_target() == CacheLocation::Project;
                                gpui::div()
                                    .id("cache-location-project")
                                    .px_3()
                                    .py_1()
                                    .rounded_sm()
                                    .text_sm()
                                    .bg(if selected {
                                        rgb(accent())
                                    } else {
                                        rgb(surface_alt())
                                    })
                                    .text_color(if selected {
                                        rgb(cta_text())
                                    } else {
                                        rgb(text_secondary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            state.set_cache_location(
                                                CacheLocation::Project,
                                                cx,
                                            );
                                        },
                                    ))
                                    .child("Project (.mima)")
                            }),
                    )
                    .child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Per-project strings, glossaries, and backups. Existing caches move when the project is opened or saved."),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Config directory"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(
                                config_dir()
                                    .map(|d| short_path(&d))
                                    .unwrap_or_else(|| "—".into()),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Prompt files"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(
                                prompts_dir()
                                    .map(|d| short_path(&d))
                                    .unwrap_or_else(|| "—".into()),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Edit prompts/rpgmaker.txt to customize the AI instructions.\nTokens: {{SOURCE_LANG}}, {{TARGET_LANG}}, {{PRONOUN_RULES}}, {{INSTRUCTION}}, {{GLOSSARY}}."),
            )
            .child(
                gpui::div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Projects and settings are stored as plain JSON — edit or back them up freely."),
            )
            .child(gpui::div().h(px(1.)).w_full().bg(rgb(border())))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Local-only analytics"),
                            )
                            .child(
                                gpui::div()
                                    .w_full()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Strings/images translated, tokens used, projects, models and providers are recorded only in ~/.config/Mima/analytics.jsonl and never sent online. Disable to stop collecting new events; existing history remains until cleared."),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("analytics-toggle")
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .bg(if self.settings.analytics_enabled {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_color(if self.settings.analytics_enabled {
                                rgb(cta_text())
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.settings.analytics_enabled =
                                        !state.settings.analytics_enabled;
                                    save_settings(&state.settings);
                                    state.log(format!(
                                        "Local analytics {}",
                                        if state.settings.analytics_enabled {
                                            "enabled"
                                        } else {
                                            "disabled"
                                        }
                                    ));
                                    cx.notify();
                                },
                            ))
                            .child(if self.settings.analytics_enabled {
                                "On"
                            } else {
                                "Off"
                            }),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(
                                mima_core::analytics::analytics_path()
                                    .map(|p| short_path(&p))
                                    .unwrap_or_else(|| "~/.config/Mima/analytics.jsonl".into()),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("analytics-clear-btn")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.clear_analytics_data(cx);
                                },
                            ))
                            .child("Clear analytics data"),
                    ),
            );
        storage_card
    }
}
