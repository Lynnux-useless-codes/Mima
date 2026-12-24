fn load_projects() -> Vec<ProjectEntry> {
    let mut list: Vec<ProjectEntry> = Vec::new();

    // New location first; migrate from the old ~/.config/mima if present.
    if let Some(file) = projects_file() {
        if let Ok(s) = std::fs::read_to_string(&file) {
            if let Ok(parsed) = serde_json::from_str::<Vec<ProjectEntry>>(&s) {
                list = parsed;
            }
        }
    }
    if list.is_empty() {
        if let Ok(s) = std::fs::read_to_string(
            std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config/mima/projects.json"))
                .unwrap_or_default(),
        ) {
            if let Ok(parsed) = serde_json::from_str::<Vec<ProjectEntry>>(&s) {
                list = parsed;
            }
        }
    }

    // Older entries have no id yet — mint one per project.
    let mut changed = false;
    for p in &mut list {
        if p.id.is_empty() {
            p.id = new_project_id();
            changed = true;
        }
    }
    if changed {
        save_projects(&list);
    }
    list
}

/// Drop stale `--demo` projects from the persisted project list and their
/// leftover config cache/session folders. A live demo session's process is
/// still running and its path exists, so it is kept until that window closes.
fn cleanup_demo_projects_on_disk() {
    let Some(file) = projects_file() else { return };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let Ok(mut list) = serde_json::from_str::<Vec<ProjectEntry>>(&text) else {
        return;
    };
    let current_pid = std::process::id();
    let is_stale_demo = |p: &ProjectEntry| {
        if !mima_core::demo::is_demo_artifact_path(&p.path) {
            return false;
        }
        let path_exists = PathBuf::from(&p.path).exists();
        if !path_exists {
            return true;
        }
        match mima_core::demo::demo_session_info(&p.path) {
            Some((_, pid)) => pid != current_pid && !mima_core::demo::demo_pid_live(pid),
            // Legacy persistent config demo folder (removed at startup) or
            // some other non-session demo path: never keep it around.
            None => true,
        }
    };
    let removed: Vec<ProjectEntry> = list
        .iter()
        .filter(|p| is_stale_demo(p))
        .cloned()
        .collect();
    if removed.is_empty() {
        return;
    }
    list.retain(|p| !is_stale_demo(p));
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
    for entry in removed {
        if let Some((session, _)) = mima_core::demo::demo_session_info(&entry.path) {
            if PathBuf::from(&entry.path).exists() {
                let _ = std::fs::remove_dir_all(&session);
            }
        }
        if let Some(cfg) = mima_core::config_dir() {
            if !entry.id.is_empty() {
                let _ = std::fs::remove_dir_all(
                    cfg.join("cache").join("projects").join(&entry.id),
                );
            }
        }
    }
}

/// Remove one entry from the persisted project index (matched by id or path).
fn remove_project_from_disk(id: &str, path: &str) {
    let Some(file) = projects_file() else { return };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let Ok(mut list) = serde_json::from_str::<Vec<ProjectEntry>>(&text) else {
        return;
    };
    let before = list.len();
    list.retain(|p| p.id != id && p.path != path);
    if list.len() == before {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

fn save_projects(projects: &[ProjectEntry]) {
    let Some(file) = projects_file() else { return };
    // Merge with what's already on disk so concurrent instances never drop
    // each other's projects (which used to mint new ids and orphan caches).
    let mut merged: Vec<ProjectEntry> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<ProjectEntry>>(&s).ok())
        .unwrap_or_default();
    for p in projects {
        match merged.iter_mut().find(|e| e.path == p.path) {
            Some(existing) => *existing = p.clone(),
            None => merged.push(p.clone()),
        }
    }
    if let Ok(json) = serde_json::to_string_pretty(&merged) {
        // Atomic write: a full disk must never leave a truncated index.
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

fn load_settings() -> Settings {
    let Some(file) = settings_file() else { return Settings::default() };
    let mut settings: Settings = std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    // Normalize legacy hosts that embedded the port ("http://127.0.0.1:11434").
    if let Some(idx) = settings.ollama_host.rfind(':') {
        if let Ok(port) = settings.ollama_host[idx + 1..].parse::<u16>() {
            settings.ollama_port = port;
            settings.ollama_host.truncate(idx);
        }
    }
    settings
}

fn save_settings(settings: &Settings) {
    if let Some(file) = settings_file() {
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let tmp = file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        }
    }
}

// ─── Scrollbars ──────────────────────────────────────────────────────────

/// Geometry of a virtualized list's scrollbar, if it scrolls.
#[derive(Clone, Copy)]
struct ScrollGeom {
    /// Thumb top inside the track.
    top: f32,
    /// Thumb length.
    len: f32,
    /// Viewport length (track length).
    track: f32,
    /// Scroll position from the top, positive.
    offset: f32,
    /// Maximum scroll position.
    max: f32,
}

fn scrollbar_geom(handle: &gpui::UniformListScrollHandle) -> Option<ScrollGeom> {
    let st = handle.0.borrow();
    let last = st.last_item_size?;
    let track: f32 = last.item.height.into();
    let content: f32 = last.contents.height.into();
    scrollbar_geom_for_content(&handle.0.borrow(), content, track)
}

/// Scrollbar geometry when the content/track heights are known up front (so
/// the thumb appears on the first frame, before layout has been measured).
fn scrollbar_geom_for_content(
    st: &gpui::UniformListScrollState,
    content: f32,
    track: f32,
) -> Option<ScrollGeom> {
    if track <= 1.0 || content <= track + 1.0 {
        return None;
    }
    let offset: f32 = (-st.base_handle.offset().y).into();
    let max = (content - track).max(1.0);
    let frac = (offset / max).clamp(0.0, 1.0);
    let len = ((track / content) * track).clamp(24.0, track);
    let top = frac * (track - len);
    Some(ScrollGeom {
        top,
        len,
        track,
        offset,
        max,
    })
}

/// Drag-and-click scrollbar: grabbing the thumb follows the pointer, clicking
/// the track jumps there and keeps dragging from the new position.
fn scrollbar_overlay(
    geom: ScrollGeom,
    handle: gpui::UniformListScrollHandle,
    target: ScrollTarget,
    weak: gpui::WeakEntity<AppState>,
    dragging: bool,
) -> gpui::Stateful<gpui::Div> {
    let inner_track = (geom.track - 4.0).max(1.0);
    let thumb_top = geom.top.min((inner_track - geom.len).max(0.0));
    let handle_for_event = handle.clone();
    let thumb_w = if dragging { 6.0 } else { 4.0 };
    gpui::div()
        .id(("scrollbar", target as usize))
        .absolute()
        .top(px(2.))
        .right(px(0.))
        .w(px(10.))
        .h(px(inner_track))
        .rounded_full()
        .hover(|s| s.bg(rgb(surface_alt())))
        .child(
            gpui::div()
                .absolute()
                .top(px(0.))
                .right(px(3.))
                .w(px(4.))
                .h(px(inner_track))
                .bg(rgb(border_soft()))
                .rounded_full(),
        )
        .child(
            gpui::div()
                .absolute()
                .top(px(thumb_top))
                .right(px(3.))
                .w(px(thumb_w))
                .h(px(geom.len))
                .bg(if dragging {
                    rgb(accent())
                } else {
                    rgb(text_faint())
                })
                .rounded_full()
                .hover(|s| s.w(px(6.)).right(px(2.)).bg(rgb(text_secondary()))),
        )
        .on_mouse_down(
            gpui::MouseButton::Left,
            move |ev: &gpui::MouseDownEvent, _w, cx: &mut gpui::App| {
                let Some(geom) = scrollbar_geom(&handle_for_event) else {
                    return;
                };
                let Some(entity) = weak.upgrade() else { return };
                let y: f32 = ev.position.y.into();
                let track_top: f32 = handle_for_event
                    .0
                    .borrow()
                    .base_handle
                    .bounds()
                    .top()
                    .into();
                let inner = (geom.track - 4.0).max(1.0);
                let thumb_top = geom.top.min((inner - geom.len).max(0.0));
                let travel = (inner - geom.len).max(1.0);
                let local = y - track_top - 2.0;

                let start_pos =
                    if local >= thumb_top - 2.0 && local <= thumb_top + geom.len + 2.0 {
                        geom.offset
                    } else {
                        // Jump so the clicked point becomes the thumb centre.
                        let frac = ((local - geom.len * 0.5) / travel).clamp(0.0, 1.0);
                        frac * geom.max
                    };
                handle_for_event.0.borrow().base_handle.set_offset(gpui::Point::new(
                    px(0.),
                    px(-start_pos),
                ));
                let _ = entity.update(cx, |state: &mut AppState, cx| {
                    state.scroll_drag = Some(ScrollDrag {
                        target,
                        start_y: y,
                        start_pos,
                        max: geom.max,
                        travel,
                    });
                    cx.notify();
                });
            },
        )
}

// ─── Context menu helpers ────────────────────────────────────────────────

fn menu_item(
    id: (&'static str, usize),
    label: &str,
    enabled: bool,
    handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    menu_item_inner(id, None, label, enabled, handler)
}

fn menu_item_with_icon(
    id: (&'static str, usize),
    icon: &'static str,
    label: &str,
    enabled: bool,
    handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    menu_item_inner(id, Some(icon), label, enabled, handler)
}

