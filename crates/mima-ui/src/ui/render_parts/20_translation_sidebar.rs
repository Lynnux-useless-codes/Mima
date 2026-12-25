impl AppState {
    fn render_translation_sidebar(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let search_active = !self.search_query.trim().is_empty();
        let translated_of = |idx: usize, table: &mima_core::StringTable| {
            !table.strings[idx]
                .translation
                .as_deref()
                .unwrap_or("")
                .is_empty()
        };

        // (file, count, done) rows for the list.
        let mut rows: Vec<(String, usize, usize)> = match self.table.as_ref() {
            Some(table) => {
                if search_active {
                    self.search_hits
                        .iter()
                        .map(|(f, v)| {
                            let done = v
                                .iter()
                                .filter(|&&i| translated_of(i, table))
                                .count();
                            (f.clone(), v.len(), done)
                        })
                        .collect()
                } else {
                    self.groups
                        .iter()
                        .map(|(f, v)| {
                            let done = v
                                .iter()
                                .filter(|&&i| translated_of(i, table))
                                .count();
                            (f.clone(), v.len(), done)
                        })
                        .collect()
                }
            }
            None => Vec::new(),
        };
        rows.sort_by(|a, b| a.0.cmp(&b.0));

        let files = std::sync::Arc::new(rows);
        let labels = {
            let paths: Vec<String> = files.iter().map(|row| row.0.clone()).collect();
            std::sync::Arc::new(compact_source_labels(&paths))
        };
        let files_weak = cx.entity().downgrade();
        let mut sidebar = gpui::div()
            .flex()
            .flex_col()
            .w_56()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();

        let mut tab_strip = gpui::div()
            .id("project-tab-strip")
            .flex()
            .w_full()
            .gap_1()
            .px_2()
            .py_2()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()));
        for (index, (tab, label, icon_path)) in [
            (ProjectTab::Strings, "Strings", None),
            (
                ProjectTab::Images,
                "Images",
                Some("assets/svgs/image.svg@32"),
            ),
            (ProjectTab::TextFiles, "Text files", None),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.project_tab == tab;
            tab_strip = tab_strip.child(
                gpui::div()
                    .id(("project-tab", index))
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if active {
                        rgb(border())
                    } else {
                        rgb(surface())
                    })
                    .bg(if active {
                        rgb(surface_alt())
                    } else {
                        rgb(surface())
                    })
                    .text_sm()
                    .font_weight(if active {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        rgb(text_primary())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, w, cx| {
                            state.set_project_tab(tab, cx);
                            if tab == ProjectTab::Images {
                                state.image_view_focus.focus(w);
                            }
                            cx.notify();
                        },
                    ))
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(match icon_path {
                                Some(path) => gpui::img(path)
                                    .w(px(16.))
                                    .h(px(16.))
                                    .into_any_element(),
                                None => gpui::div().into_any_element(),
                            })
                            .child(label),
                    ),
            );
        }
        sidebar = sidebar.child(tab_strip);

        if self.project_tab == ProjectTab::Images {
            sidebar = sidebar.child(self.render_images_sidebar(cx));
        } else if self.project_tab == ProjectTab::TextFiles {
            sidebar = sidebar.child(self.render_text_files_sidebar(cx));
        } else {
            sidebar = sidebar.child(self.render_translation_search_box(w, cx));

        sidebar = sidebar.child(
            gpui::div()
                .px_4()
                .py_2()
                .text_sm()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(text_faint()))
                .child(if search_active {
                    format!("RESULTS · {} files", self.search_hits.len())
                } else {
                    "FILES".to_string()
                }),
        );

        if search_active && self.search_hits.is_empty() {
            sidebar = sidebar.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No matches"),
            );
        }

        // Virtualized file list — same trick as the strings table.
        let list = gpui::uniform_list(
                "files-list",
                files.len(),
                move |range, _w, cx: &mut App| {
                    let files = files.clone();
                    let labels = labels.clone();
                    let weak = files_weak.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);

                    range
                        .map(|fi| {
                            let file = &files[fi].0;
                            let label = labels[fi].clone();
                            let tip = file.clone();
                            let count = files[fi].1;
                            let done = files[fi].2;
                            let selected =
                                state.selected_file.as_deref() == Some(file.as_str());

                            let (bg, tc) = if selected {
                                (rgb(surface_alt()), rgb(text_primary()))
                            } else {
                                (rgb(surface()), rgb(text_secondary()))
                            };

                            let badge = if done == count && count > 0 {
                                rgb(green())
                            } else if done > 0 {
                                rgb(yellow())
                            } else {
                                rgb(text_faint())
                            };

                            let click_entity = weak.clone();
                            let f = file.clone();
                            gpui::div()
                                .id(("sb-file", fi))
                                .flex()
                                .items_center()
                                .h(px(32.))
                                .w_full()
                                .min_w_0()
                                .px_4()
                                .gap_2()
                                .bg(bg)
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(
                                    move |_ev: &gpui::ClickEvent,
                                          _w: &mut gpui::Window,
                                          cx: &mut App| {
                                        let _ = click_entity.update(
                                            cx,
                                            |state: &mut AppState,
                                             cx: &mut gpui::Context<AppState>| {
                                                if state.menu.is_some() {
                                                    return;
                                                }
                                                state.commit_edit(cx);
                                                state.selected_range = None;
                                                state.selection_anchor = None;
                                                state.selected_file = Some(f.clone());
                                                cx.notify();
                                            },
                                        );
                                    },
                                )
                                .tooltip(move |_w, cx| {
                                    let text = tip.clone();
                                    cx.new(move |_| CheatTooltip { text }).into()
                                })
                                .child(gpui::div().w_2().h_2().rounded_full().bg(badge))
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .text_color(tc)
                                        .child(label),
                                )
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .text_color(rgb(text_faint()))
                                        .child(format!("{done}/{count}")),
                                )
                        })
                        .collect()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(self.files_scroll.clone());
        let mut files_wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
        if let Some(geom) = scrollbar_geom(&self.files_scroll) {
            files_wrap = files_wrap.child(scrollbar_overlay(
                geom,
                self.files_scroll.clone(),
                ScrollTarget::Files,
                cx.entity().downgrade(),
                self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Files),
            ));
        }
        sidebar = sidebar.child(files_wrap);
        }
        sidebar
    }
}
