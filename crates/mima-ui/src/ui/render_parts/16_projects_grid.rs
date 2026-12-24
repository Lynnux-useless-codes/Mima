impl AppState {
    fn render_projects_grid(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut grid = gpui::div()
            .id("project-grid")
            .flex()
            .flex_wrap()
            .gap_4()
            .w_full();

        for (pi, entry) in self.projects.iter().enumerate() {
            let root_missing = !project_root_available(&entry.path);
            let translation_running = self.project_translation_running(entry);
            let translation_done =
                entry.strings > 0 && entry.translated >= entry.strings;
            let project_icon = if root_missing {
                "assets/svgs/folder-warning.svg"
            } else if translation_running {
                "assets/svgs/folder-open.svg"
            } else if translation_done {
                "assets/svgs/folder-check.svg"
            } else {
                "assets/svgs/folder-base.svg"
            };
            let frac = if entry.strings > 0 {
                entry.translated as f32 / entry.strings as f32
            } else {
                0.0
            };
            let engine_tag = if entry.engine.to_ascii_lowercase().contains("kirikiri") {
                "KiriKiri"
            } else if entry.engine.to_ascii_lowercase().contains("ren") {
                "Ren'Py"
            } else if entry.engine.to_ascii_lowercase().contains("tyrano") {
                "Tyrano"
            } else if entry.engine.contains("MZ") {
                "MZ"
            } else if entry.engine.contains("MV") {
                "MV"
            } else {
                "—"
            };

            grid = grid.child(
                gpui::div()
                    .id(("proj-card", pi))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_80()
                    .px_4()
                    .py_4()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .hover(|s| s.border_color(rgb(accent())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            if state.menu.is_some() {
                                return;
                            }
                            if let Some(e) = state.projects.get(pi) {
                                let p = e.path.clone();
                                if !project_root_available(&p) {
                                    state.toast(
                                        ToastKind::Error,
                                        format!(
                                            "Project root folder isn't found or reachable: {p}"
                                        ),
                                        cx,
                                    );
                                    cx.notify();
                                    return;
                                }
                                state.open_path(PathBuf::from(p), cx);
                                cx.notify();
                            }
                        },
                    ))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(
                            move |state: &mut Self,
                                  ev: &gpui::MouseDownEvent,
                                  _w,
                                  cx| {
                                let x: f32 = ev.position.x.into();
                                let y: f32 = ev.position.y.into();
                                state.menu = Some(ContextMenuState {
                                    target: MenuTarget::Project(pi),
                                    x,
                                    y,
                                    submenu_open: false,
                                });
                                cx.notify();
                            },
                        ),
                    )
                    // Row 1: icon + title
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .child(
                                gpui::img(project_icon)
                                    .w(px(32.))
                                    .h(px(32.))
                                    .flex_shrink_0(),
                            )
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_base()
                                    .cjk_font_for(&entry.name)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child(entry.name.clone()),
                            )
                            .child(
                                {
                                    let mut row = gpui::div();
                                    if entry.encryption.is_some() {
                                        row = row.child(encryption_badge("Encrypted"));
                                    }
                                    row
                                },
                            ),
                    )
                    // Row 2: path
                    .child(
                        gpui::div()
                            .w_full()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .truncate()
                            .child(entry.path.clone()),
                    )
                    // Row 3: engine tag + progress counter
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .px_2()
                                    .bg(rgb(surface_alt()))
                                    .rounded_sm()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(text_secondary()))
                                    .child(engine_tag),
                            )
                            .child(
                                {
                                    let mut row = gpui::div();
                                    if let Some(enc) = entry.encryption.as_deref() {
                                        row = row.child(
                                            gpui::div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(yellow()))
                                                .child(
                                                    gpui::img("assets/svgs/encryption.svg@14")
                                                        .w(px(13.))
                                                        .h(px(13.))
                                                        .flex_shrink_0(),
                                                )
                                                .child(enc.to_string()),
                                        );
                                    }
                                    row
                                },
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_faint()))
                                    .child(format!(
                                        "{} / {} strings",
                                        entry.translated, entry.strings
                                    )),
                            ),
                    )
                    // Row 4: progress bar
                    .child(
                        gpui::div()
                            .w_full()
                            .h_1()
                            .bg(rgb(surface_alt()))
                            .rounded_full()
                            .child(
                                gpui::div()
                                    .w(gpui::relative(frac))
                                    .h_1()
                                    .bg(rgb(accent()))
                                    .rounded_full(),
                            ),
                    ),
            );
        }
        grid
    }
}
