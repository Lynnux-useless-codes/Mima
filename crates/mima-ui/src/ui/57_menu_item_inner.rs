fn menu_item_inner(
    id: (&'static str, usize),
    icon: Option<&'static str>,
    label: &str,
    enabled: bool,
    handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let item = gpui::div()
        .id(id)
        .px_3()
        .py_2()
        .text_sm()
        .text_color(if enabled { rgb(text_primary()) } else { rgb(text_faint()) })
        .hover(move |s| if enabled { s.bg(rgb(surface_alt())) } else { s });
    let item = if let Some(icon) = icon {
        item.flex()
            .items_center()
            .gap_2()
            .child(
                gpui::img(icon)
                    .w(px(22.))
                    .h(px(22.))
                    .flex_shrink_0(),
            )
            .child(
                gpui::div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(label.to_string()),
            )
    } else {
        item.truncate().child(label.to_string())
    };
    item.on_click(move |ev, w, cx| {
        if enabled {
            handler(ev, w, cx);
        }
    })
}

fn with_submenu_hover(
    item: gpui::Stateful<gpui::Div>,
    weak: gpui::WeakEntity<AppState>,
) -> gpui::Stateful<gpui::Div> {
    item.on_hover(move |hovered: &bool, _w, cx: &mut gpui::App| {
        if !*hovered {
            return;
        }
        let weak = weak.clone();
        cx.spawn(move |cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(450))
                    .await;
                let _ = weak.update(&mut cx, |state: &mut AppState, cx| {
                    if state.menu.is_some() {
                        if let Some(menu) = state.menu.as_mut() {
                            menu.submenu_open = true;
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    })
}

fn menu_divider() -> gpui::Div {
    gpui::div().h(px(1.)).my_1().bg(rgb(border()))
}

// ─── Background loader ───────────────────────────────────────────────────

/// Find the actual game root inside a picked folder: RPG Maker games keep
/// their data in `data/`, sometimes under `Game/` or `www/`. Returns the
/// folder that contains `data/System.json` if one of the candidates works.
fn resolve_game_root(p: &std::path::Path) -> PathBuf {
    // Ren'Py: allow selecting the game root or its inner `game/` folder.
    if p.join("game").is_dir() {
        return p.to_path_buf();
    }
    if p.file_name().map(|n| n == "game").unwrap_or(false) {
        if let Some(parent) = p.parent() {
            if parent.join("renpy").is_dir() || parent.join("lib").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    let candidates = [
        p.to_path_buf(),
        p.join("Game"),
        p.join("www"),
        p.join("www").join("Game"),
    ];
    for c in candidates {
        if c.join("data").join("System.json").is_file() {
            return c;
        }
    }
    p.to_path_buf()
}

fn prompts_dir() -> Option<PathBuf> {
    let dir = config_dir()?.join("prompts");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Seed the editable prompt files on first run so users can tweak them.
fn ensure_prompt_files() {
    if let Some(dir) = prompts_dir() {
        let rpgm = dir.join("rpgmaker.txt");
        if !rpgm.exists() {
            let _ = std::fs::write(&rpgm, mima_core::translate::DEFAULT_RPGM_PROMPT);
        }
        let generic = dir.join("generic.txt");
        if !generic.exists() {
            let _ = std::fs::write(&generic, mima_core::translate::DEFAULT_GENERIC_PROMPT);
        }
        let kirikiri = dir.join("kirikiri.txt");
        if !kirikiri.exists() {
            let _ = std::fs::write(&kirikiri, mima_core::translate::DEFAULT_KIRIKIRI_PROMPT);
        }
        let renpy = dir.join("renpy.txt");
        if !renpy.exists() {
            let _ = std::fs::write(&renpy, mima_core::translate::DEFAULT_RENPY_PROMPT);
        }
        let tyrano = dir.join("tyrano.txt");
        if !tyrano.exists() {
            let _ = std::fs::write(&tyrano, mima_core::translate::DEFAULT_TYRANO_PROMPT);
        }
        let livemaker = dir.join("livemaker.txt");
        if !livemaker.exists() {
            let _ = std::fs::write(
                &livemaker,
                mima_core::translate::DEFAULT_LIVEMAKER_PROMPT,
            );
        }
        let artemis = dir.join("artemis.txt");
        if !artemis.exists() {
            let _ = std::fs::write(
                &artemis,
                mima_core::translate::DEFAULT_ARTEMIS_PROMPT,
            );
        }
        let image = dir.join("image_text.txt");
        if !image.exists() {
            let _ = std::fs::write(
                &image,
                mima_core::translate::DEFAULT_IMAGE_TEXT_PROMPT,
            );
        }
    }
}

/// The user-editable prompt template for text baked into images.
fn load_image_text_prompt() -> String {
    prompts_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("image_text.txt")).ok())
        .unwrap_or_else(|| mima_core::translate::DEFAULT_IMAGE_TEXT_PROMPT.to_string())
}

/// The user-editable prompt template for an engine, if the file exists.
fn load_prompt_template(engine: EngineId) -> Option<String> {
    let name = match engine {
        EngineId::RpgMakerMv | EngineId::RpgMakerMz => "rpgmaker.txt",
        EngineId::Kirikiri => "kirikiri.txt",
        EngineId::RenPy => "renpy.txt",
        EngineId::TyranoScript => "tyrano.txt",
        EngineId::LiveMaker => "livemaker.txt",
        EngineId::Artemis => "artemis.txt",
        EngineId::Unsupported => "generic.txt",
    };
    prompts_dir()
        .map(|d| d.join(name))
        .filter(|p| p.exists())
        .and_then(|p| std::fs::read_to_string(p).ok())
}

/// Keep only supported extraction groups (standard data files + bookshelf).
fn prune_unsupported(table: &mut mima_core::StringTable) {
    table.strings.retain(|s| {
        let file = s.key.split('#').next().unwrap_or("");
        // Any data/*.json is appliable: typed keys and generic JSON-pointer
        // keys are both handled by the applier. Extra text files and plugin
        // parameters live outside data/.
        (file.ends_with(".json") && !file.contains('/'))
            || file.starts_with("bookshelf/")
            || file == "js/plugins.js"
            || file.starts_with("js/plugins/")
            || file.contains(".xp3/")
            || file.ends_with(".ks")
            || (file.ends_with(".lsb") && (file.contains(".dat/") || file.contains(".exe/")))
            || (file.ends_with(".ast")
                || (file.ends_with(".tbl") && file.contains("list_windows"))
                || (file.ends_with(".lua") && file.contains("system/")))
            || (file.starts_with("renpy/") && file.ends_with(".rpy"))
    });
}

fn cache_file_for(root: &std::path::Path) -> Option<PathBuf> {
    Some(config_dir()?.join("cache").join(cache_key(root)))
}

/// Look up a project id by path directly from projects.json (covers stale
/// in-memory lists when several instances are open).
fn project_id_on_disk(path: &str) -> Option<String> {
    let file = projects_file()?;
    let text = std::fs::read_to_string(file).ok()?;
    let list: Vec<ProjectEntry> = serde_json::from_str(&text).ok()?;
    list.into_iter()
        .find(|e| e.path == path)
        .map(|e| e.id)
        .filter(|id| !id.is_empty())
}

/// CUID-like unique id for a project: time prefix + 64 random bits (hex).
fn new_project_id() -> String {
    use std::io::Read as _;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut bytes = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    }
    let rand_part: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("m{millis:x}{rand_part}")
}

/// Directory for one project's cache files.
fn cache_dir_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    match location {
        CacheLocation::Project => game_path.map(|path| PathBuf::from(path).join(".mima")),
        CacheLocation::Config => Some(
            config_dir()?
                .join("cache")
                .join("projects")
                .join(id),
        ),
    }
}

fn cache_path_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("strings.jsonl"))
}

fn glossary_path_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("glossary.json"))
}

fn backup_dir_for(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    Some(cache_dir_for(id, game_path, location)?.join("backup"))
}

/// Return the preferred cache path, copying an existing cache from the other
/// location once so switching storage does not make a project look empty.
fn prepare_cache_path(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = cache_path_for(id, game_path, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = cache_path_for(id, game_path, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

fn prepare_glossary_path(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = glossary_path_for(id, game_path, location)?;
    if preferred.is_file() {
        return Some(preferred);
    }
    let alternate = glossary_path_for(id, game_path, location.other())?;
    if alternate.is_file() {
        if let Some(parent) = preferred.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::copy(&alternate, &preferred);
        if preferred.is_file() {
            return Some(preferred);
        }
        return Some(alternate);
    }
    Some(preferred)
}

/// Backups stay where they were written so Undo keeps working after a switch.
fn existing_backup_dir(
    id: &str,
    game_path: Option<&str>,
    location: CacheLocation,
) -> Option<PathBuf> {
    let preferred = backup_dir_for(id, game_path, location)?;
    if preferred.exists() {
        return Some(preferred);
    }
    let alternate = backup_dir_for(id, game_path, location.other())?;
    if alternate.exists() {
        return Some(alternate);
    }
    Some(preferred)
}

/// A project is usable only when its root folder exists and can be read.
fn project_root_available(path: &str) -> bool {
    let root = std::path::Path::new(path);
    root.is_dir() && std::fs::read_dir(root).is_ok()
}

