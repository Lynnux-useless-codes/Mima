impl AppState {
    fn render_translation_table(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let visible = match &self.sim_rows {
            Some(rows) => rows.clone(),
            None => self.visible_strings(),
        };

        let mut table_div = gpui::div()
            .id("table-panel")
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

        // table header — proper widths
        table_div = table_div.child(
            gpui::div()
                .flex()
                .px_4()
                .py_3()
                .gap_4()
                .bg(rgb(surface()))
                .border_b_1()
                .border_color(rgb(border()))
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("Source"),
                )
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("Translation — click to edit"),
                )
                .child(
                    gpui::div()
                        .w_16()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("Status"),
                ),
        );

        // Rows are virtualized: uniform_list only renders the visible
        // window, so switching between huge files is instant.
        let rows = std::sync::Arc::new(visible);
        let weak = cx.entity().downgrade();
        let list = gpui::uniform_list(
                "strings-list",
                rows.len(),
                move |range, _window, cx: &mut App| {
                    let prof = std::env::var_os("MIMA_PROFILE").is_some();
                    let prof_start = prof.then(std::time::Instant::now);
                    if prof {
                        prof_frame_tick();
                    }
                    let rows = rows.clone();
                    let weak = weak.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);
                    let Some(table) = state.table.as_ref() else {
                        return Vec::new();
                    };

                    let plain = std::env::var("MIMA_SIM_PLAIN").is_ok();
                    let nl_repl = if std::env::var("MIMA_SIM_NOGLYPH").is_ok() {
                        "  "
                    } else {
                        " ⏎ "
                    };
                    let items: Vec<_> = range
                        .map(|i| {
                            let idx = rows[i];
                            let row = &table.strings[idx];
                            let is_done =
                                !row.translation.as_deref().unwrap_or("").is_empty();
                            let sel = state.selected_string == Some(idx);
                            let (status_color, status_text) = if is_done {
                                if row.origin == mima_core::model::Origin::Edited {
                                    (rgb(accent()), "✎")
                                } else {
                                    (rgb(green()), "✓")
                                }
                            } else if !row.problems.is_empty() {
                                (rgb(yellow()), "⚠")
                            } else {
                                (rgb(red()), "○")
                            };

                            let src: String = if plain {
                                "PLACEHOLDER SOURCE TEXT".to_string()
                            } else {
                                clip_row_text(&row.source, nl_repl)
                            };
                            let tr: String = if plain {
                                "PLACEHOLDER TRANSLATION".to_string()
                            } else if is_done {
                                clip_row_text(
                                    row.translation.as_deref().unwrap_or(""),
                                    nl_repl,
                                )
                            } else {
                                "—".to_string()
                            };

                            let in_range = state
                                .selected_range
                                .map(|(a, b)| idx >= a && idx <= b)
                                .unwrap_or(false);
                            let row_bg: gpui::Background = if in_range {
                                gpui::rgba((accent() << 8) | 0x55).into()
                            } else if sel {
                                rgb(surface_alt()).into()
                            } else {
                                rgb(surface()).into()
                            };
                            let click_entity = weak.clone();
                            gpui::div()
                                .id(("str", idx))
                                .flex()
                                .items_center()
                                .h(px(34.))
                                .w_full()
                                .min_w_0()
                                .overflow_hidden()
                                .px_4()
                                .gap_4()
                                .bg(row_bg)
                                .border_b_1()
                                .border_color(rgb(border_soft()))
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    move |ev: &gpui::MouseDownEvent,
                                          _w: &mut gpui::Window,
                                          cx: &mut App| {
                                        let shift = ev.modifiers.shift;
                                        let _ = click_entity.update(
                                            cx,
                                            |state: &mut AppState,
                                             cx: &mut gpui::Context<AppState>| {
                                                if state.menu.is_some() {
                                                    return;
                                                }
                                                if shift {
                                                    let anchor =
                                                        state.selection_anchor.unwrap_or(idx);
                                                    let (a, b) = if anchor <= idx {
                                                        (anchor, idx)
                                                    } else {
                                                        (idx, anchor)
                                                    };
                                                    state.selected_range = Some((a, b));
                                                } else {
                                                    state.selection_anchor = Some(idx);
                                                    state.selected_range = None;
                                                }
                                                state.selected_string = Some(idx);
                                                cx.notify();
                                            },
                                        );
                                    },
                                )
                                .on_mouse_down(
                                    gpui::MouseButton::Right,
                                    {
                                        let menu_weak = weak.clone();
                                        move |ev: &gpui::MouseDownEvent,
                                              _w: &mut gpui::Window,
                                              cx: &mut App| {
                                            let x: f32 = ev.position.x.into();
                                            let y: f32 = ev.position.y.into();
                                            let _ = menu_weak.update(
                                                cx,
                                                |state: &mut AppState,
                                                 cx: &mut gpui::Context<AppState>| {
                                                    let target = match state.selected_range {
                                                        Some((a, b))
                                                            if idx >= a && idx <= b =>
                                                        {
                                                            MenuTarget::StringRange(a, b)
                                                        }
                                                        _ => MenuTarget::String(idx),
                                                    };
                                                    state.menu = Some(ContextMenuState {
                                                        target,
                                                        x,
                                                        y,
                                                        submenu_open: false,
                                                    });
                                                    cx.notify();
                                                },
                                            );
                                        }
                                    },
                                )
                                .child(
                                    gpui::div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .cjk_font_for(&src)
                                        .text_color(rgb(text_secondary()))
                                        .child(src),
                                )
                                .child({
                                    let click_weak = weak.clone();
                                    gpui::div()
                                        .id(("tr", idx))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .cjk_font_for(&tr)
                                        .text_color(if is_done {
                                            rgb(text_primary())
                                        } else {
                                            rgb(text_faint())
                                        })
                                        .hover(|s| s.bg(rgb(surface_alt())))
                                        .on_click(
                                            move |_ev: &gpui::ClickEvent,
                                                  w: &mut gpui::Window,
                                                  cx: &mut App| {
                                                let handle = click_weak.update(
                                                    cx,
                                                    |state: &mut AppState,
                                                     cx: &mut gpui::Context<AppState>| {
                                                        if state.menu.is_some() {
                                                            return None;
                                                        }
                                                        state.commit_edit(cx);
                                                        let current = state
                                                            .table
                                                            .as_ref()
                                                            .and_then(|t| {
                                                                t.strings.get(idx)
                                                            })
                                                            .and_then(|s| {
                                                                s.translation.clone()
                                                            })
                                                            .unwrap_or_default();
                                                        let cursor =
                                                            current.chars().count();
                                                        state.editing =
                                                            Some(EditState::new(
                                                                idx,
                                                                current,
                                                                cursor,
                                                            ));
                                                        let h = state
                                                            .edit_focus
                                                            .get_or_insert_with(|| {
                                                                cx.focus_handle()
                                                            })
                                                            .clone();
                                                        cx.notify();
                                                        Some(h)
                                                    },
                                                );
                                                if let Ok(Some(h)) = handle {
                                                    h.focus(w);
                                                }
                                            },
                                        )
                                        .child(tr)
                                })
                                .child(
                                    gpui::div()
                                        .w_16()
                                        .text_sm()
                                        .text_color(status_color)
                                        .child(status_text),
                                )
                        })
                        .collect();

                    if let Some(t0) = prof_start {
                        prof_frame_done(t0);
                    }
                    items
                },
            )
            .w_full()
            .h_full()
            .track_scroll(self.table_scroll.clone());
        let mut strings_wrap = gpui::div().flex_1().min_h_0().w_full().child(list);
        if let Some(geom) = scrollbar_geom(&self.table_scroll) {
            strings_wrap = strings_wrap.child(scrollbar_overlay(
                geom,
                self.table_scroll.clone(),
                ScrollTarget::Table,
                cx.entity().downgrade(),
                self.scroll_drag.map(|d| d.target) == Some(ScrollTarget::Table),
            ));
        }
        table_div = table_div.child(strings_wrap);
        table_div
    }
}
