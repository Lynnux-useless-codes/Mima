impl AppState {
    fn append_ai_model_list(
        &self,
        mut ai_card: gpui::Stateful<gpui::Div>,
        provider: AiProvider,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let provider_label = provider.label();
        ai_card = match &self.models_status {
            ModelsStatus::NotLoaded => ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Model list not loaded yet."),
            ),
            ModelsStatus::Loading => ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child(format!("Fetching models from {provider_label}…")),
            ),
            ModelsStatus::Error(e) => ai_card.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(red()))
                            .child(format!("Cannot reach {provider_label}: {e}")),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child(match provider {
                                AiProvider::Ollama => "Start it with: ollama serve",
                                AiProvider::OpenCode => {
                                    "Start it with: opencode serve (or check the server URL and password above)"
                                }
                                AiProvider::Claude => {
                                    "Check the API key and API base URL above, then refresh"
                                }
                            }),
                    ),
            ),
            ModelsStatus::Loaded => {
                if self.models.is_empty() {
                    ai_card.child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child(match provider {
                                AiProvider::Ollama => {
                                    "No models installed. Run: ollama pull <model>"
                                }
                                AiProvider::OpenCode => {
                                    "No models available. Configure a provider or credential in OpenCode, then refresh."
                                }
                                AiProvider::Claude => {
                                    "No models returned. Check that the API key is valid and has Claude model access."
                                }
                            }),
                    )
                } else {
                    let weak = cx.entity().downgrade();
                    let models = std::sync::Arc::new(self.models.clone());
                    let model_count = models.len();
                    let content_height = model_count as f32 * 58.0;
                    let list_height = content_height.min(360.0).max(1.0);
                    let list = gpui::uniform_list(
                        "model-list",
                        model_count,
                        move |range, _w, cx: &mut gpui::App| {
                            let models = models.clone();
                            let Some(entity) = weak.upgrade() else {
                                return Vec::new();
                            };
                            let (active_model, is_opencode) = {
                                let state = entity.read(cx);
                                (
                                    state.settings.active_model().to_string(),
                                    state.settings.provider == AiProvider::OpenCode,
                                )
                            };
                            range
                                .map(|mi| {
                                    let model = &models[mi];
                                    let selected = model.id == active_model;
                                    let model_id = model.id.clone();
                                    let model_name = model.name.clone();
                                    let vision = model.supports_vision == Some(true);
                                    let tier_text = match model.tier.as_str() {
                                        "go" => "Go".to_string(),
                                        "free" => "Free".to_string(),
                                        "local" => "Local".to_string(),
                                        "claude" => "Claude".to_string(),
                                        other if !other.is_empty() => other.to_string(),
                                        _ => String::new(),
                                    };
                                    let tier_color = match model.tier.as_str() {
                                        "go" => rgb(accent()),
                                        "free" => rgb(green()),
                                        "claude" => rgb(yellow()),
                                        _ => rgb(text_faint()),
                                    };
                                    let cost_text = match (model.input_cost, model.output_cost) {
                                        (Some(i), Some(o)) if i > 0.0 || o > 0.0 => {
                                            Some(format!("${i:.2} in / ${o:.2} out per 1M tokens"))
                                        }
                                        _ => None,
                                    };
                                    let mut details = gpui::div()
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            gpui::div()
                                                .text_sm()
                                                .truncate()
                                                .text_color(if selected {
                                                    rgb(text_primary())
                                                } else {
                                                    rgb(text_secondary())
                                                })
                                                .child(model_id.clone()),
                                        );
                                    if model_name != model_id {
                                        details = details.child(
                                            gpui::div()
                                                .text_xs()
                                                .truncate()
                                                .text_color(rgb(text_faint()))
                                                .child(model_name),
                                        );
                                    }
                                    if let Some(cost) = &cost_text {
                                        details = details.child(
                                            gpui::div()
                                                .text_xs()
                                                .truncate()
                                                .text_color(rgb(text_faint()))
                                                .child(cost.clone()),
                                        );
                                    }
                                    let click_weak = entity.downgrade();
                                    let n = model_id.clone();
                                    let mut row = gpui::div()
                                        .id(("model", mi))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .w_full()
                                        .h(px(58.))
                                        .px_3()
                                        .rounded_md()
                                        .overflow_hidden()
                                        .bg(if selected {
                                            rgb(surface_alt())
                                        } else {
                                            rgb(surface())
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            rgb(accent())
                                        } else {
                                            rgb(border())
                                        })
                                        .hover(|s| s.bg(rgb(surface_alt())))
                                        .on_click(move |_ev: &gpui::ClickEvent,
                                                        _w: &mut gpui::Window,
                                                        cx: &mut gpui::App| {
                                            let Some(entity) = click_weak.upgrade() else {
                                                return;
                                            };
                                            let n = n.clone();
                                            let _ = entity.update(
                                                cx,
                                                |state: &mut AppState,
                                                 cx: &mut gpui::Context<AppState>| {
                                                    state.settings.set_active_model(n);
                                                    save_settings(&state.settings);
                                                    state.log(format!(
                                                        "Model set to {}",
                                                        state.settings.active_model()
                                                    ));
                                                    if is_opencode {
                                                        state.fetch_usage(cx);
                                                    }
                                                    cx.notify();
                                                },
                                            );
                                        })
                                        .child(if selected {
                                            gpui::div()
                                                .text_sm()
                                                .text_color(rgb(accent()))
                                                .child("✓")
                                        } else {
                                            gpui::div()
                                                .text_sm()
                                                .text_color(rgb(text_faint()))
                                                .child("○")
                                        })
                                        .child(details);
                                    if !tier_text.is_empty() {
                                        row = row.child(
                                            gpui::div()
                                                .px_1()
                                                .rounded_sm()
                                                .text_xs()
                                                .bg(rgb(surface_alt()))
                                                .text_color(tier_color)
                                                .child(tier_text),
                                        );
                                    }
                                    if vision {
                                        row = row.child(
                                            gpui::div()
                                                .px_1()
                                                .rounded_sm()
                                                .text_xs()
                                                .bg(rgb(surface_alt()))
                                                .text_color(rgb(text_faint()))
                                                .child("vision"),
                                        );
                                    }
                                    row
                                })
                                .collect::<Vec<_>>()
                        },
                    )
                    .w_full()
                    .h(px(list_height))
                    .track_scroll(self.models_scroll.clone());
                    let mut list_wrap = gpui::div()
                        .id("model-list-wrap")
                        .relative()
                        .flex()
                        .w_full()
                        .rounded_md()
                        .bg(rgb(surface()))
                        .overflow_hidden()
                        .on_scroll_wheel(cx.listener(
                            |_state: &mut Self,
                             _ev: &gpui::ScrollWheelEvent,
                             _w,
                             cx| {
                                // Scrolling the model chooser must not also
                                // scroll the settings page behind it.
                                cx.stop_propagation();
                            },
                        ))
                        .child(list);
                    if let Some(geom) = scrollbar_geom_for_content(
                        &self.models_scroll.0.borrow(),
                        content_height,
                        list_height,
                    ) {
                        list_wrap = list_wrap.child(scrollbar_overlay(
                            geom,
                            self.models_scroll.clone(),
                            ScrollTarget::Models,
                            cx.entity().downgrade(),
                            self.scroll_drag.map(|d| d.target)
                                == Some(ScrollTarget::Models),
                        ));
                    }
                    ai_card.child(list_wrap)
                }
            }
        };
        ai_card
    }
}
