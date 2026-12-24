# UI guide (`crates/mima-ui/src/main.rs`)

Mima's desktop UI is a GPUI module rooted at
`crates/mima-ui/src/main.rs`. The root holds imports and `include!("ui/..")`
lines; feature fragments (all <=400 lines) live under
`crates/mima-ui/src/ui/` and its feature subdirectories (`render_parts/`,
`analytics_page/`, `cheats_page/`, `save_editor/`, `images_panel/`,
`modal_parts/`, `save_modal_parts/`). Read the relevant fragment and reuse
existing helpers/patterns rather than inventing new abstractions.

### Fragment layout rules

- `include!` is textual at the parent module scope (it cannot be used inside a
  function or `impl` block). Put new methods in a `impl AppState { ... }` block
  or free functions in a new fragment file, then add
  `include!("subdir/file.rs")` at module scope at the bottom of the owning
  fragment/file.
- Nested include paths resolve relative to the *including* file's directory.
- Keep every `.rs` file at or below 400 lines (ideally 200-350). Split render
  functions with private `AppState` helper methods returning GPUI elements;
  preserve element order, IDs, spacing, listeners and state mutations.
- When moving code one directory deeper, add one extra `../` to relative
  `include_bytes!`/`include_str!` paths.

## Structure

- Theme colors: `ThemeFile` + palette getters (`surface()`, `border()`,
  `text_primary()`, `accent()`, `green()`, `red()`, `yellow()`, etc.). Test new
  UI in both light/dark themes; custom theme comes from `custom.theme`.
- `AppState` holds all mutable app state (game/table/groups, selection/edit,
  projects/glossary, settings/models/provider usage, image editor caches,
  save editor, cheats/launcher, MCP handle, analytics events/filters, toast).
- Top-level `NavPage`: Projects, SaveEditor, Cheats, Analytics, Settings,
  Glossary. Render method dispatches branches near the bottom.
- Settings tabs (`SettingsTab`): AI Engine, Translation, Appearance, Storage,
  Games, System Check, MCP Server. Each tab builds a card (`ai_card`,
  `tr_card`, `theme_card`, `storage_card`, `games_card`, `checks_card`,
  `mcp_card`) and the selected card is placed in scrollable
  `settings-content`.
- Inline tables/lists often use `gpui::uniform_list` + `UniformListScrollHandle`
  + `.track_scroll(handle)` + `scrollbar_overlay(...)`; small variable lists
  can use div rows.

## Event handling & state updates

- Synchronous UI callbacks: `cx.listener(move |state: &mut Self, ev, w, cx| { ...; cx.notify(); })`.
- When building uniform_list rows, use `let weak = cx.entity().downgrade();`
  and raw `on_click`/`on_mouse_down` closures that upgrade via
  `weak.update(cx, |state, cx| ...)`; read cloned snapshot state before
  building rows to avoid borrow issues.
- Background work:
  - `cx.spawn(move |this: WeakEntity<Self>, cx: &mut AsyncApp| { ... })`
  - `cx.background_spawn(async move { blocking_core_call() }).await`
  - update UI with `this.update(&mut cx, |state, cx| { ...; cx.notify(); })`.
  - Capture owned/cloned data (config, strings, paths); don't borrow `self`
    into `'static` tasks.
  - Guard stale results with project/game path or generation counters where
    relevant (image scan/explain jobs).
- Toasts: `self.toast(ToastKind::Error|Info, message, cx)`. For batch denials,
  `apply_batch` pushes source previews to `ai_denied` and `finish_translation`
  shows the final summary; keep this behavior.

## Layout & spacing

- Prefer explicit pixel spacing for new/modified layouts:
  `.gap(px(16.))`, `.p(px(20.))`, `.px(px(12.))`, `.py(px(6.))`.
- GPUI Tailwind-like helpers (`gap_4()`, `p_4()`, etc.) exist; when a user asks
  to fix gaps/spacing, inspect and use explicit `px(...)` values.
- Use `.w_full().flex_1().min_w_0().min_h_0()` carefully inside scroll areas.
- Use `.overflow_hidden()` + `.truncate()` for long paths/model names.
- The main content area uses `px_8().py_6()`; pages typically return a
  `gpui::Div` or `Stateful<Div>` with `.flex().flex_col().gap(...)`.
- Tables: header row with muted uppercase labels, rows with `border_b_1()`
  `border_color(border_soft())`, hover `bg(surface_alt())`, consistent widths
  for numeric columns. Clickable rows use `.rounded_md().border_1()` with
  accent border when selected.

## Scrolling pitfalls

- Nested scrollable areas (model chooser, dropdowns, modals) must:
  1. Use their own scroll handle (`UniformListScrollHandle` is the existing
     pattern) with `.track_scroll(handle.clone())`.
  2. Sit in a `relative()` wrapper with `.overflow_hidden()`.
  3. Add `.on_scroll_wheel(cx.listener(|_state, _ev, _w, cx| cx.stop_propagation()))`
     on the wrapper so scrolling the inner area doesn't also scroll Settings/page.
  4. Render a scrollbar with `scrollbar_geom_for_content(...)` +
     `scrollbar_overlay(...)` and add the new target to `ScrollTarget` plus the
     drag catcher match near the bottom of `render`.
- Example: `cheats-locale-options` dropdown and Settings `model-list`.
- When a scrollable list's data changes, reset its scroll handle to a fresh
  `UniformListScrollHandle::new()` (e.g. on provider/model refresh).

## Modals / editors

- Modal backdrops use `.occlude().absolute()` over the window; panels clamp to
  window size (`panel_w = ..min(win_w - 48.)`, scrollable body with sticky
  footer). See save field/fields modals, image text edit, text style modal.
- Long text headers should be single-line/truncated; body scrolls; actions stay
  visible in a footer.
- Image editor supports per-image Undo/Redo snapshots while preserving cached
  translations; region edits save `Images.jsonl` immediately after changes.

## Analytics page (reference layout)

- Full-width page with explicit gaps (`px(20.)`). Header has title + LOCAL ONLY
  badge + refresh. Controls card groups Time period, Token display, Project
  filter with uppercase section labels and flex-wrap. Four summary cards use
  `analytics_stat_card` (colored accent bar, title, value, subtitle). Charts
  are built from flex columns with computed bar heights:
  - Translation activity: grouped blue (strings) / green (images) vertical bars.
  - Token usage: stacked input blue / output green bars, honoring TokenFilter.
  - Axis labels show first/middle/last bucket. Details table only shows
    non-empty buckets. Projects/models sections have token bars and hover rows.

## Settings UI patterns

- Provider selector toggles active backend (`set_provider`); switching resets
  model list/usage and triggers fetch/health.
- OpenCode section has URL/password editable inputs using
  `settings_text_input(SettingsInputField::..., ...)` (generic line edit
  helper with `LineEditState` and focus handle), Apply/Local service buttons,
  usage panel and model chooser.
- Storage has cache location, config/prompt paths, and Local-only analytics
  toggle + Clear analytics data.
- System Check tab runs `mima_core::system_check::run_all_checks` in the
  background (Bubblewrap probe, umu-run/Proton/shell/Python/Hyprland, active
  provider health/model, CJK font/fontconfig, config writable) and shows
  status rows; Cheats disables sandbox/offline controls with a
  `(disabled: Bubblewrap not found)` note when bwrap is unavailable.
- Toggles use the existing pill-style buttons (`On`/`Off`, accent bg).

## Rebuilding

After UI changes, build both debug and release inside `nix develop` if the
user is running the binary. Restart is required for a running Mima process to
pick up a rebuilt binary.
