impl AppState {
    fn render_cheat_game_row(
        &self,
        game: &CheatGameEntry,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let selected = self.cheat_selected.as_deref() == Some(game.path.as_str());
        let missing = !std::path::Path::new(&game.path).is_dir();
        let click_path = game.path.clone();
        let hover_enter = game.path.clone();
        let hover_leave = game.path.clone();
        let hovered = self.cheat_hovered.as_deref() == Some(game.path.as_str());
        let is_running = self
            .cheat_game_process
            .as_ref()
            .map(|p| p.game_path == game.path && p.closing_at.is_none())
            .unwrap_or(false);
        let name = if game.name.trim().is_empty() {
            std::path::Path::new(&game.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| game.path.clone())
        } else {
            game.name.clone()
        };
        let subtitle = if missing {
            "folder missing".to_string()
        } else {
            game.engine.clone()
        };
        let mut row = gpui::div()
            .id(gpui::SharedString::new(format!("cheat-game:{}", game.path)))
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .px_2()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(if selected {
                rgb(accent())
            } else {
                rgb(surface())
            })
            .bg(if selected {
                rgb(surface_alt())
            } else {
                rgb(surface())
            })
            .cursor_pointer()
            .hover(|s| s.bg(rgb(surface_alt())))
            .on_hover(cx.listener(
                move |state: &mut Self,
                      hovered: &bool,
                      _w,
                      cx| {
                    let changed = if *hovered {
                        if state.cheat_hovered.as_deref()
                            != Some(hover_enter.as_str())
                        {
                            state.cheat_hovered = Some(hover_enter.clone());
                            true
                        } else {
                            false
                        }
                    } else if state.cheat_hovered.as_deref()
                        == Some(hover_leave.as_str())
                    {
                        state.cheat_hovered = None;
                        true
                    } else {
                        false
                    };
                    if changed {
                        cx.notify();
                    }
                },
            ))
            .on_click(cx.listener(
                move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                    state.select_cheat_game(click_path.clone(), true, cx);
                },
            ));
        let fav_path = game.path.clone();
        row = row.child(cheat_row_action(
            gpui::SharedString::new(format!("cheat-fav:{}", game.path)),
            if game.favorite { "★" } else { "☆" },
            if game.favorite {
                "Unpin favorite"
            } else {
                "Pin favorite"
            },
            if game.favorite { yellow() } else { text_faint() },
            cx,
            move |state, cx| {
                state.toggle_cheat_favorite(fav_path.clone(), cx);
            },
        ));
        row = row.child(
            gpui::img("assets/svgs/cheats.svg@18")
                .w(px(16.))
                .h(px(16.))
                .flex_shrink_0(),
        );
        row = row.child(save_row_key_canvas(
            &name,
            &subtitle,
            rgb(if missing { red() } else { text_faint() }),
        ));
        if hovered {
            let launch_path = game.path.clone();
            let (launch_glyph, launch_tip, launch_color) = if is_running {
                ("■", "Stop game", red())
            } else {
                ("▶", "Launch game", accent())
            };
            row = row.child(cheat_row_action(
                gpui::SharedString::new(format!(
                    "cheat-row-launch:{}",
                    game.path
                )),
                launch_glyph,
                launch_tip,
                launch_color,
                cx,
                move |state, cx| {
                    if is_running {
                        state.close_cheat_game(cx);
                    } else {
                        state.quick_launch_cheat_game(launch_path.clone(), cx);
                    }
                },
            ));
            let folder_path = game.path.clone();
            let go_relink = missing;
            row = row.child(cheat_row_action(
                gpui::SharedString::new(format!(
                    "cheat-row-folder:{}",
                    game.path
                )),
                if missing { "🔗" } else { "📁" },
                if missing {
                    "Relink folder…"
                } else {
                    "Open folder"
                },
                text_secondary(),
                cx,
                move |state, cx| {
                    if go_relink {
                        state.choose_relink_cheat_game(folder_path.clone(), cx);
                    } else {
                        state.open_cheat_game_folder(folder_path.clone(), cx);
                    }
                },
            ));
            let log_path = game.path.clone();
            row = row.child(cheat_row_action(
                gpui::SharedString::new(format!("cheat-row-log:{}", game.path)),
                "📄",
                "Open log",
                text_secondary(),
                cx,
                move |state, cx| {
                    state.open_cheat_game_log(log_path.clone(), cx);
                },
            ));
            let remove_path = game.path.clone();
            row = row.child(cheat_row_action(
                gpui::SharedString::new(format!(
                    "cheat-row-remove:{}",
                    game.path
                )),
                "✕",
                "Remove from history",
                red(),
                cx,
                move |state, cx| {
                    state.remove_cheat_game(remove_path.clone(), cx);
                },
            ));
        }
        row
    }
}
