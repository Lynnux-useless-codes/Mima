impl AppState {
    fn render_cheats_launch_card(
        &self,
        selected_path: &str,
        name: &str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let selected_entry = self
            .cheat_games
            .iter()
            .find(|g| g.path == selected_path)
            .cloned();
        let selected_exe = selected_entry
            .as_ref()
            .and_then(|e| e.executable.clone())
            .or_else(|| self.cheat_executables.first().cloned());
        let selected_locale = selected_entry.as_ref().and_then(|e| e.locale.clone());
        let online = selected_entry.as_ref().map(|e| e.online).unwrap_or(false);
        let raw = selected_entry.as_ref().map(|e| e.raw).unwrap_or(false);
        let bwrap_available = self.bwrap_available;
        let selected_process = self
            .cheat_game_process
            .as_ref()
            .filter(|p| p.game_path == selected_path);
        let running = selected_process.is_some();
        let closing = selected_process
            .map(|p| p.closing_at.is_some())
            .unwrap_or(false);
        let exe_label = selected_exe
            .clone()
            .unwrap_or_else(|| "No executable found".into());
        let locale_label = cheat_locale_label(selected_locale.as_deref());
        let mode_label = if raw {
            "Raw (no sandbox)"
        } else if !bwrap_available {
            "Sandbox unavailable (Bubblewrap not found)"
        } else if online {
            "Online sandbox"
        } else {
            "Offline sandbox"
        };
        let launch_summary = format!("{exe_label} · {locale_label} · {mode_label}");
        let launch_button: gpui::Stateful<gpui::Div> = if closing {
            gpui::div()
                .id("cheats-launch-game")
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .py(px(8.))
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()))
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(text_faint()))
                .child("Closing…")
        } else if running {
            let proc_label = selected_process
                .map(|p| {
                    if p.phase == CheatLaunchPhase::Starting {
                        format!("{} · Starting…", p.executable)
                    } else {
                        p.executable.clone()
                    }
                })
                .unwrap_or_default();
            gpui::div()
                .id("cheats-launch-game")
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .py(px(8.))
                .rounded_md()
                .bg(rgb(red()))
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(0xFFFFFF))
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.launch_or_close_cheat_game(cx);
                    },
                ))
                .child(format!("■ Close game · {proc_label}"))
        } else {
            let enabled = selected_exe.is_some();
            gpui::div()
                .id("cheats-launch-game")
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .py(px(8.))
                .rounded_md()
                .bg(rgb(if enabled { accent() } else { surface_alt() }))
                .border_1()
                .border_color(rgb(if enabled { accent() } else { border() }))
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(if enabled { 0xFFFFFF } else { text_faint() }))
                .opacity(if enabled { 1.0 } else { 0.7 })
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.launch_or_close_cheat_game(cx);
                    },
                ))
                .child("▶ Launch game")
        };
        let mut launch_card = gpui::div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .p_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(text_faint()))
                                    .child("LAUNCH"),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_primary()))
                                    .child(launch_summary),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-launch-options-toggle")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_3()
                            .py(px(6.))
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(if self.cheat_launch_options_open {
                                rgb(accent())
                            } else {
                                rgb(border())
                            })
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.cheat_launch_options_open =
                                        !state.cheat_launch_options_open;
                                    if !state.cheat_launch_options_open {
                                        state.cheat_exe_dropdown_open = false;
                                        state.cheat_locale_dropdown_open = false;
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(if self.cheat_launch_options_open {
                                "▴ Launch options"
                            } else {
                                "▾ Launch options"
                            }),
                    )
                    .child(launch_button),
            );
        if let Some(proc) = selected_process {
            let (status_label, status_color) = match proc.phase {
                CheatLaunchPhase::Starting => ("Starting…", yellow()),
                CheatLaunchPhase::Running => ("Running", green()),
                CheatLaunchPhase::RunningNoWindow => {
                    ("No window detected", yellow())
                }
            };
            let detail = match proc.phase {
                CheatLaunchPhase::Starting => format!(
                    "{} — waiting for a game window (pid {})",
                    proc.executable, proc.pid
                ),
                CheatLaunchPhase::Running => match proc
                    .window_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                {
                    Some(title) => format!(
                        "{} — window: {title}",
                        proc.executable
                    ),
                    None => format!(
                        "{} — window detected (pid {})",
                        proc.executable, proc.pid
                    ),
                },
                CheatLaunchPhase::RunningNoWindow => format!(
                    "{} — process alive, no window detected after {}s (pid {})",
                    proc.executable,
                    CHEAT_WINDOW_TIMEOUT.as_secs(),
                    proc.pid
                ),
            };
            launch_card = launch_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py(px(6.))
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .child(
                        gpui::div()
                            .px_2()
                            .py(px(1.))
                            .rounded_full()
                            .bg(rgb(status_color))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .child(status_label),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .cjk_font_for(&detail)
                            .child(detail),
                    ),
            );
        }
        if let Some(report) = self
            .cheat_last_launch
            .as_ref()
            .filter(|report| report.game_path == selected_path)
        {
            launch_card = launch_card.child(self.render_cheats_launch_report(
                selected_path,
                report,
                cx,
            ));
        }

        if self.cheat_launch_options_open {
            for child in self.render_cheats_launch_options(
                selected_path,
                name,
                selected_entry.as_ref(),
                selected_exe.as_deref(),
                selected_locale.as_deref(),
                bwrap_available,
                cx,
            ) {
                launch_card = launch_card.child(child);
            }
            if let Some(proc) = selected_process {
                launch_card = launch_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!(
                            "{}: {} (pid {}) — log {}",
                            proc.phase.label(),
                            proc.executable,
                            proc.pid,
                            proc.log_file.display()
                        )),
                );
            }
        }
        launch_card
    }
}
