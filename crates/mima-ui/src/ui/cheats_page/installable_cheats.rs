impl AppState {
    fn render_cheats_installable_children(
        &self,
        selected_root: &std::path::Path,
        engine_label: &str,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::Div> {
        let cheats = mima_core::cheats::available_cheats(
            selected_root,
            self.cheat_selected_engine,
        );
        let mut children: Vec<gpui::Div> = Vec::new();
        if cheats.is_empty() {
            let message = match self.cheat_selected_engine {
                EngineId::Kirikiri => "KiriKiri has no generic installable cheats yet. Use the Save Editor hop if this folder contains a KSD/KDT save.",
                EngineId::TyranoScript => "TyranoScript has no generic installable cheats yet. Use the Save Editor hop if this folder contains a Tyrano save.",
                EngineId::LiveMaker => "LiveMaker has no generic installable cheats yet. Use the Save Editor hop if this folder contains a LiveMaker save.",
                EngineId::Artemis => "Artemis has no generic installable cheats yet. Use the Save Editor hop if this folder contains an Artemis save.",
                _ => "Mima didn't recognize an engine with installable cheats in this folder. Games made with RPG Maker MV/MZ or Ren'Py show engine cheats here; the Save Editor still works for supported save files.",
            };
            children.push(
            gpui::div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .w_full()
                .p_5()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::img("assets/svgs/cheats.svg@40")
                        .w(px(40.))
                        .h(px(40.)),
                )
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_secondary()))
                        .child("No installable cheats for this engine"),
                )
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .text_center()
                        .child(message),
                )
            );
        } else {
            children.push(
            gpui::div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .child(format!("INSTALLABLE CHEATS · {}", engine_label)),
                )
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Restart the game after installing or uninstalling."),
                )
            );
        for cheat in cheats {
            let installed = cheat.installed;
            let action_id = cheat.id.to_string();
            let (busy, busy_install) = match &self.cheat_installing {
                Some((path, id, install))
                    if std::path::Path::new(path) == selected_root
                        && id == &cheat.id =>
                {
                    (true, *install)
                }
                _ => (false, false),
            };
            let card = gpui::div()
                .flex()
                .items_start()
                .gap_3()
                .w_full()
                .p_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(if installed {
                    rgb(accent())
                } else {
                    rgb(border())
                })
                .rounded_lg()
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            gpui::div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_primary()))
                                        .child(cheat.title.to_string()),
                                )
                                .child(
                                    gpui::div()
                                        .px_2()
                                        .py(px(1.))
                                        .rounded_full()
                                        .bg(rgb(surface_alt()))
                                        .border_1()
                                        .border_color(rgb(border_soft()))
                                        .text_xs()
                                        .text_color(if installed {
                                            rgb(accent())
                                        } else {
                                            rgb(text_faint())
                                        })
                                        .child(if busy {
                                            "Working…"
                                        } else if installed {
                                            "Installed"
                                        } else {
                                            "Not installed"
                                        }),
                                ),
                        )
                        .child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_secondary()))
                                .child(cheat.description.to_string()),
                        )
                        .child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child(cheat.note.to_string()),
                        ),
                )
                .child(
                    gpui::div()
                        .id(gpui::SharedString::new(format!(
                            "cheat-toggle:{}",
                            cheat.id
                        )))
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_4()
                        .py_1()
                        .rounded_md()
                        .bg(if installed {
                            rgb(surface_alt())
                        } else if busy {
                            rgb(border())
                        } else {
                            rgb(accent())
                        })
                        .border_1()
                        .border_color(if installed {
                            rgb(border())
                        } else {
                            rgb(accent())
                        })
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if installed || busy {
                            rgb(text_secondary())
                        } else {
                            rgb(0xFFFFFF)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if busy {
                                s
                            } else if installed {
                                s.bg(rgb(border()))
                            } else {
                                s.opacity(0.9)
                            }
                        })
                        .on_click(cx.listener(
                            move |state: &mut Self,
                                  _ev: &gpui::ClickEvent,
                                  _w,
                                  cx| {
                                state.set_cheat_installed(
                                    action_id.clone(),
                                    !installed,
                                    cx,
                                );
                            },
                        ))
                        .child(if busy {
                            if busy_install {
                                "Installing…"
                            } else {
                                "Uninstalling…"
                            }
                        } else if installed {
                            "Uninstall"
                        } else {
                            "Install"
                        }),
                );
            children.push(card);
        }
        }
        children
    }
}
