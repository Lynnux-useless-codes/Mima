use gpui::prelude::FluentBuilder as _;

impl AppState {
    fn render_project_settings_translation_tab(
        &self,
        mut content: gpui::Stateful<gpui::Div>,
        cx: &mut gpui::Context<Self>,
        source: &str,
        target: &str,
        app_source: &str,
        app_target: &str,
        app_style: &str,
        style_override: Option<&str>,
        translate_plugins: bool,
        is_tyrano: bool,
        force_tyrano_replace: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let mut source_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, lang) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .enumerate()
        {
            let selected = source == *lang;
            let app_default = app_source == *lang;
            let lang = *lang;
            source_row = source_row.child(
                gpui::div()
                    .id(("project-source", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.project_settings.as_mut() {
                                draft.source_override = if app_default {
                                    None
                                } else {
                                    Some(lang.to_string())
                                };
                            }
                            cx.notify();
                        },
                    ))
                    .child(lang),
            );
        }

        let mut target_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, lang) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .enumerate()
        {
            let selected = target == *lang;
            let app_default = app_target == *lang;
            let lang = *lang;
            target_row = target_row.child(
                gpui::div()
                    .id(("project-target", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.project_settings.as_mut() {
                                draft.target_override = if app_default {
                                    None
                                } else {
                                    Some(lang.to_string())
                                };
                            }
                            cx.notify();
                        },
                    ))
                    .child(lang),
            );
        }

        let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, (key, label)) in [
            ("default", "Default"),
            ("faithful", "Faithful"),
            ("natural", "Natural"),
            ("localized", "Localized"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = match style_override {
                Some(value) => value == key,
                None => key == "default",
            };
            style_row = style_row.child(
                gpui::div()
                    .id(("project-style", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.project_settings.as_mut() {
                                draft.style_override = if key == "default" {
                                    None
                                } else {
                                    Some(key.to_string())
                                };
                            }
                            cx.notify();
                        },
                    ))
                    .child(label),
            );
        }

        content = content.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .min_w_0()
                .p_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("TRANSLATION"),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Source language"),
                        )
                        .child(source_row),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Target language"),
                        )
                        .child(target_row),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Style"),
                        )
                        .child(style_row),
                )
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .w_full()
                        .min_w_0()
                        .child(
                            gpui::div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .text_color(rgb(text_secondary()))
                                        .child("Translate plugin scripts"),
                                )
                                .child(
                                    gpui::div()
                                        .w_full()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(
                                            "Also translate hardcoded strings in js/plugins (including subfolders). \
                                             Off by default; toggling re-extracts the string list.",
                                        ),
                                ),
                        )
                        .child(
                            gpui::div()
                                .id("project-translate-plugins")
                                .flex_shrink_0()
                                .px_3()
                                .py_1()
                                .rounded_full()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .bg(if translate_plugins {
                                    rgb(accent())
                                } else {
                                    rgb(surface_alt())
                                })
                                .text_color(if translate_plugins {
                                    rgb(cta_text())
                                } else {
                                    rgb(text_secondary())
                                })
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(
                                    |state: &mut Self, _ev, _w, cx| {
                                        if let Some(draft) = state.project_settings.as_mut() {
                                            draft.translate_plugins =
                                                !draft.translate_plugins;
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(if translate_plugins { "On" } else { "Off" }),
                        ),
                )
                .when(is_tyrano, |card| {
                    card.child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .w_full()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_secondary()))
                                            .child("Forced translate (replace scripts)"),
                                    )
                                    .child(
                                        gpui::div()
                                            .w_full()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child(
                                                "TyranoScript: directly replace scenario text instead of writing a \
                                                 lang_set language pack. Off uses data/others/lang/mima.json when \
                                                 supported; turn on for old engines, JS/expr strings, or dialogue auto-fit.",
                                            ),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .id("project-force-tyrano-replace")
                                    .flex_shrink_0()
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .bg(if force_tyrano_replace {
                                        rgb(accent())
                                    } else {
                                        rgb(surface_alt())
                                    })
                                    .text_color(if force_tyrano_replace {
                                        rgb(cta_text())
                                    } else {
                                        rgb(text_secondary())
                                    })
                                    .hover(|s| s.bg(rgb(border())))
                                    .on_click(cx.listener(
                                        |state: &mut Self, _ev, _w, cx| {
                                            if let Some(draft) = state.project_settings.as_mut() {
                                                draft.force_tyrano_replace =
                                                    !draft.force_tyrano_replace;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .child(if force_tyrano_replace { "On" } else { "Off" }),
                            ),
                    )
                })
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!(
                            "App defaults: {app_source} → {app_target} · {app_style} style. Selecting a different value overrides it for this project."
                        )),
                )
                .child(
                    gpui::div()
                        .id("project-use-defaults")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                if let Some(draft) = state.project_settings.as_mut() {
                                    draft.source_override = None;
                                    draft.target_override = None;
                                    draft.style_override = None;
                                }
                                cx.notify();
                            },
                        ))
                        .child("Use app defaults for all"),
                ),
        );
        content
    }
}
