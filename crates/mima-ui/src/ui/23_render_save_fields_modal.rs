impl AppState {
    /// Whole-save list of field explanations/notes. Rows open the detail modal.
    fn render_save_fields_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (rows, scroll) = {
            let modal = self.save_fields_modal.as_ref()?;
            (modal.rows.clone(), modal.scroll.clone())
        };
        let total = rows.len();
        let explained = rows
            .iter()
            .filter(|r| {
                self.save_knowledge
                    .get(&r.key)
                    .and_then(|k| k.explained_at)
                    .is_some()
            })
            .count();
        let noted = rows
            .iter()
            .filter(|r| {
                self.save_knowledge
                    .get(&r.key)
                    .map(|k| !k.note.trim().is_empty())
                    .unwrap_or(false)
            })
            .count();
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 820.0_f32.min(win_w - 48.0);
        let panel_h = 620.0_f32.min(win_h - 80.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("save-fields-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.save_fields_modal = None;
                    cx.notify();
                }),
            );

        let mut panel = gpui::div()
            .id("save-fields-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .h(px(panel_h))
            .flex()
            .flex_col()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .px_5()
                    .py_4()
                    .border_b_1()
                    .border_color(rgb(border_soft()))
                    .child(
                        gpui::img("assets/svgs/floppy-pencil.svg@30")
                            .w(px(30.))
                            .h(px(30.))
                            .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Field explanations"),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child(format!(
                                        "{total} field{} · {explained} explained · {noted} noted",
                                        if total == 1 { "" } else { "s" }
                                    )),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("save-fields-close-x")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                                state.save_fields_modal = None;
                                cx.notify();
                            }))
                            .child("Close"),
                    ),
            );

        if rows.is_empty() {
            panel = panel.child(
                gpui::div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No fields in this save."),
            );
        } else {
            let rows_arc = std::sync::Arc::new(rows);
            let weak = cx.entity().downgrade();
            let list = gpui::uniform_list(
                "save-fields-list",
                rows_arc.len(),
                move |range, _w, cx: &mut App| {
                    let rows = rows_arc.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);
                    range
                        .map(|i| {
                            let row = &rows[i];
                            let k = state.save_knowledge.get(&row.key);
                            let note = k.map(|k| k.note.trim().to_string()).unwrap_or_default();
                            let explained = k.and_then(|k| k.explained_at).is_some();
                            let stale = k.map(|k| k.stale).unwrap_or(false);
                            let first_meaning = k.and_then(|k| k.meanings.first());
                            let (line2, line2_color) = if !note.is_empty() {
                                (format!("Note: {note}"), accent())
                            } else if explained && stale {
                                ("AI guess is outdated — re-explain".to_string(), yellow())
                            } else if let Some(m) = first_meaning {
                                (
                                    format!(
                                        "{} · {} · {} evidence",
                                        m.confidence,
                                        m.label,
                                        m.evidence.len()
                                    ),
                                    text_secondary(),
                                )
                            } else if explained {
                                (
                                    "AI could not make a supported guess".to_string(),
                                    text_faint(),
                                )
                            } else {
                                ("Not explained yet".to_string(), text_faint())
                            };
                            let weak_row = weak.clone();
                            let key = row.key.clone();
                            gpui::div()
                                .id(gpui::SharedString::new(format!(
                                    "save-field-row:{}",
                                    row.key
                                )))
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(2.))
                                .w_full()
                                .h(px(54.))
                                .px_5()
                                .py_1()
                                .border_b_1()
                                .border_color(rgb(border_soft()))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(surface_alt())))
                                .on_click(move |_ev: &gpui::ClickEvent,
                                               _w: &mut gpui::Window,
                                               cx: &mut App| {
                                    let _ = weak_row.update(
                                        cx,
                                        |state: &mut AppState, cx| {
                                            state.open_save_field_modal(key.clone(), cx);
                                        },
                                    );
                                })
                                .child(
                                    gpui::div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .w_full()
                                        .min_w_0()
                                        .child(
                                            gpui::div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(text_primary()))
                                                .cjk_font_for(&row.key)
                                                .child(row.key.clone()),
                                        )
                                        .child(
                                            gpui::div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(text_faint()))
                                                .child(format!(
                                                    "{} · {}",
                                                    row.type_label, row.count
                                                )),
                                        ),
                                )
                                .child(
                                    gpui::div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(rgb(line2_color))
                                        .cjk_font_for(&line2)
                                        .child(line2),
                                )
                                .into_any_element()
                        })
                        .collect()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(scroll);
            panel = panel.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(list),
            );
        }

        panel = panel.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .px_5()
                .py_3()
                .border_t_1()
                .border_color(rgb(border_soft()))
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Click a field for details. Right-click keys in the editor to add notes or re-explain."),
                )
                .child(
                    gpui::div()
                        .id("save-fields-close-footer")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                            state.save_fields_modal = None;
                            cx.notify();
                        }))
                        .child("Close"),
                ),
        );
        Some((backdrop, panel))
    }

}
