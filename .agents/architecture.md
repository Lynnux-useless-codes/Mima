# Architecture

## Workspace dependency direction

```
mima-core  (no UI dependency; pure Rust + serde/reqwest/image/etc.)
   ▲                   ▲
   │                   │
mima-ui  ─────────► mima-mcp  (UI can embed the MCP HTTP server)
```

- Keep engine/game logic, providers, OCR, analytics and save formats in
  `mima-core` with unit tests.
- `mima-ui` renders and mutates app state; avoid putting protocol/format logic
  in `main.rs` when it belongs in core.
- `mima-mcp` reads/writes the same on-disk state as the desktop app and runs
  translation jobs using core `translate_batch`.

## On-disk state

Config directory: `~/.config/Mima` (older `~/.config/Lynnux/Mima` migrates on
first access; see `mima-core/src/paths.rs`).

| Path | Contents |
| --- | --- |
| `~/.config/Mima/settings.json` | Provider selection/model, host/URL credentials, languages, batch size, theme, MCP port, cache location, games prefix, `analytics_enabled`. |
| `~/.config/Mima/projects.json` | Registered projects (`id`, name, path, engine, encryption label, counts, overrides, `translate_plugins`, `force_tyrano_replace`). |
| `~/.config/Mima/analytics.jsonl` | Local-only analytics events. |
| `~/.config/Mima/saves.jsonl` | Save Editor field notes + AI explanations. |
| `~/.config/Mima/save_history.json` | Recent Save Editor files/folders. |
| `~/.config/Mima/prompts/` | Editable prompt templates seeded from defaults (`rpgmaker.txt`, `generic.txt`, `image_text.txt`, etc.). |
| `~/.config/Mima/custom.theme` | Custom theme hex values. |
| `~/.config/Mima/cheats.json` | Cheats/launcher game history, options, favorites, prefixes. |
| `~/.config/Mima/demo-sessions/mima-demo-<pid>-<stamp>/Mima Demo Game/www` | Ephemeral `mima --demo` fixture, cache and backups; removed on window close/startup (legacy `demo-game/` cleaned too). |
| `~/.config/Mima/cache/projects/<id>/strings.jsonl` | Project string cache (or `<game>/.mima/strings.jsonl` when cache location is `project`). |
| `~/.config/Mima/cache/projects/<id>/Images.jsonl` | Per-image OCR regions, styles, check/hide masks. |
| `~/.config/Mima/cache/projects/<id>/glossary.json` | Project glossary. |
| `~/.config/Mima/cache/projects/<id>/backup/` | Original files/archive payloads for byte-exact Undo. |
| `<game>/extract/` | Explicit image export output (`Export` button). |
| `<game>/.mima/tmp/prompt.png` | Masked image sent to vision model for inspection. |

KiriKiri protected archives and RPG Maker encrypted assets keep their original
wrapper on disk; previews are decoded into temp/cache files.

## Core model

`model.rs`:
- `StringTable { game_name, engine, language, encryption, strings }`
- `GameString { key, source, translation, origin, keep, problems }`
- `Origin`: `None`, `Machine`, `Edited` (human-protected), `Adopted`.

Stable `key` values identify strings across re-extraction (e.g.
`Map001.json#e2/p0/i74`). `cache.rs` saves/loads JSONL and merges previous
translations when re-extracting; bump `CACHE_VERSION` when the cache contract or
encryption metadata changes, and preserve compatible translations.

## Engine pipeline

`adapter.rs::detect_engine` identifies `RpgMakerMv`, `RpgMakerMz`, `RenPy`,
`Kirikiri` or `Unsupported` from files on disk. See
[`engines.md`](engines.md) for per-engine extraction/apply details.

Typical flow:
1. UI/MCP open project -> `extract_*` fills `StringTable` and cache.
2. UI translates selected strings / whole file / whole project or MCP starts a
   job -> `translate_batch` updates table and saves cache after each batch.
3. Apply -> engine-specific `apply_*` backs up originals then writes
   translations/images. Undo restores from backup.

## UI architecture (`mima-ui/src/main.rs` + `mima-ui/src/ui/`)

- `main.rs` is a small module root with imports and `include!("ui/..")` lines.
  UI code is split into <=400-line fragments under `src/ui/`: `AppState`/type
  definitions, event/action methods, page renderers (`ui/render_parts/`,
  `ui/analytics_page/`, `ui/cheats_page/`, `ui/save_editor/`,
  `ui/images_panel/`), modal helpers (`ui/modal_parts/`,
  `ui/save_modal_parts/`), and tests. Large modules in core/MCP follow the same
  root-file + subdirectory `include!` pattern.
- `AppState` (defined in `ui/14_appstate.rs`, constructed in `ui/15_new.rs`)
  holds game path, `StringTable`, projects, glossary, image state, save editor
  state, cheats/launcher state, settings, models, provider usage, analytics
  events/filters, toast, locks, etc.
- `NavPage` selects top-level pages: Projects, SaveEditor, Cheats, Analytics,
  Settings, Glossary. The main `render` method dispatches pages near the bottom.
- Settings has internal tabs (`SettingsTab`): AI Engine, Translation,
  Appearance, Storage, Games, System Check, MCP Server. System Check is fed by
  `mima_core::system_check`; Cheats uses its Bubblewrap state to disable
  sandbox/offline controls and label why.
- Long-lived background work uses `cx.spawn` + `cx.background_spawn` and
  `async_channel` for incremental results (translation batches, OCR, save
  explanations). Always guard stale results with paths/generation counters.
- `mima_core::TranslationLock` prevents UI + MCP jobs from running on the same
  project cache at once.
- Many helper structs implement small inline editors (`LineEditState`, modals,
  context menus, scrollbars). Follow existing patterns rather than adding a new
  UI framework.

## MCP architecture (`mima-mcp`)

- `http.rs` serves MCP Streamable HTTP on `127.0.0.1:11205/mcp` (+ `/health`);
  `main.rs --stdio` runs line-delimited JSON-RPC for clients that spawn it.
- `rpc.rs` handles `initialize`, `tools/list`, `tools/call`, etc.
- `tools.rs` contains tool definitions and most read/write tool implementations
  (projects, strings, translation, encryption inspection, saves dispatch).
- `saves.rs` implements Save Editor MCP tools (read/stage/confirm writes with
  `.bak` backups).
- `store.rs` reads app settings/projects/cache read-only; `translate_settings`
  reads provider config from `settings.json`; `settings_summary` is exposed in
  project responses.
- `jobs.rs` runs one background translation job at a time, reuses
  `mima_core::translate_batch`, saves cache each batch, exposes status/cancel.
- The desktop app starts the embedded MCP server in-process; standalone
  `mima-mcp` uses `--port`/`--host`/`MIMA_MCP_PORT`.
