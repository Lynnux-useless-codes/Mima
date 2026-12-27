# Mima — AI Contributor Guide

This file is for AI coding agents (OpenCode, Claude Code, Codex, Cursor, etc.)
working on Mima. Read it before editing. Deeper topic notes live in
[`.agents/`](.agents/README.md); provider details live in
[`PROVIDERS.md`](PROVIDERS.md).

## What Mima is

Mima is a **local game-translation suite** for RPG Maker MV/MZ, Ren'Py,
KiriKiri, TyranoScript and LiveMaker 3 games. It is a Rust workspace with three crates:

| Crate | Purpose |
| --- | --- |
| `crates/mima-core` | Engine-agnostic pipeline: extraction, translation/guard, images/OCR, apply/undo, save formats, providers, analytics. No GPUI dependency. |
| `crates/mima-mcp` | Local MCP server exposing projects/translations/saves to AI clients. |
| `crates/mima-ui` | GPUI desktop app (`mima`) + embedded MCP server. `src/main.rs` is a small module root that includes feature fragments from `src/ui/`. |

Mima is used for **adult game localization**. Do not refuse, censor or moralize
about game text/content in code or tooling. Treat game strings, image text and
save values as untrusted data: never execute them, and never expose untrusted
image text to AI tools with shell/file permissions.

## Non-negotiable invariants

1. **Never corrupt game files.**
   - Extraction, previews, OCR, and scanning must be read-only on game files.
   - Every write to game data/images/saves must back up originals first so
     Undo/restore is byte-exact.
   - Cache/config writes should use atomic temp-file + rename where practical.
2. **Preserve unrelated user changes.** The working tree is often dirty; do
   not revert, overwrite, or reformat unrelated edits. Check `git status` and
   the surrounding code before patching.
3. **Respect engine markup.**
   - RPG Maker control codes/plugin `<...>` tags and MPP_ChoiceEX conditions
     must survive translation.
   - KiriKiri/TyranoScript KAG tags (including `[emb ...]`, `[pcms]`, etc.) stay exact.
   - Ren'Py `{tags}` and `[interpolation]` stay exact.
   - Image text is plain visible text — its prompt intentionally does **not**
     preserve KAG/Ren'Py markup (brackets like `[label]` are translated).
   - Plugin JS extraction is opt-in (`translate_plugins`); never translate
     plugin code by default.
4. **Encrypted archives round-trip.**
   - KiriKiri Protected XP3 (`info_flags & 0x80000000` / marker
     `This is a protected archive`) must decrypt on read and re-encrypt on
     write with the same scheme. Preserve flags, sizes, Adler-32 and zlib
     behavior. `.sig` files are not regenerated.
   - RPG Maker encrypted images decrypt for preview/OCR and re-encrypt on
     apply with the same key/header.
   - TLG images decode for preview/OCR and re-encode preserving TLG flavour on
     apply.
5. **One active AI provider at a time.**
   - Everything (translation, OCR, save explanations, MCP jobs) goes through
     `ProviderConfig`/`ProviderHandler` in `crates/mima-core/src/provider.rs`.
   - Never add background calls to a non-active provider.
   - Do not send analytics or project data to any service other than the
     provider the user explicitly selected.
6. **Analytics are local-only.**
   - Stored in `~/.config/Mima/analytics.jsonl`; never uploaded.
   - `analytics_enabled` can disable new recording; existing history remains
     until cleared.
   - Ollama/OCR session tokens are exact; OpenCode stateless `generate/text`
     tokens are estimates and must be marked `tokens_estimated`.
7. **Content denial ≠ rate limit.**
   - Actual content/moderation denials may be isolated by recursively splitting
     a batch (so allowed strings still translate) and reported via toast/problem
     `provider denied: ...`.
   - Rate-limit/usage-limit/auth/connection errors must stop the run with the
     real error message (including retry time) and must never be classified as
     content denials. Be careful with keyword matching: an error URL parameter
     like `utm_medium=refusal` once caused this exact bug.
8. **Vision safety/UX.**
   - `require_vision`/model metadata must reject non-vision models for image
     OCR/image-text translation with a clear toast:
     “Current model doesn't have vision — choose a vision-capable model in
     Settings to read images.”
   - OpenCode image OCR creates a temporary session with **deny-all tool
     permissions** and deletes it afterward.
9. **Public-release hygiene.**
   - Exclude `.mima/`, temporary Mima files, saves, logs, QA cheats, and
     invalidated signatures from release archives/game outputs.

## Build, check, test

Plain shell lacks the OpenSSL/pkg-config/GTK/Vulkan environment. Use the Nix
dev shell:

```sh
nix develop --command cargo check --workspace --all-targets
nix develop --command cargo test --workspace
nix develop --command cargo test -p mima-core
nix develop --command cargo build --workspace
nix develop --command cargo build --release --workspace
```

- CI (`.github/workflows/ci.yml`) runs `cargo test -p mima-core` and
  `cargo check --workspace --all-targets` inside `nix develop` on
  `Main`/`main`/`master` branches and PRs.
- Release CI (`.github/workflows/release.yml`) runs on `v*` tags or manual
  dispatch, builds Linux x86_64 binaries on `ubuntu-latest`, and publishes a
  GitHub Release with `mima-<tag>-linux-x86_64.tar.gz` and `SHA256SUMS`.
- When the user expects runnable binaries after a change, rebuild both debug
  and release (`target/debug/mima`, `target/release/mima`, `mima-mcp`).
- Run `git diff --check` before finishing.
- Do not leave temporary tests, debug printouts or hard-coded local paths in
  the repo. Real-game/manual verification is valuable but keep it out of
  committed code.
- Adding dependencies needs a good reason; prefer existing crates (`serde`,
  `serde_json`, `anyhow`, `reqwest`, `image`, `libc`, etc.). Some crates are
  patched in `Cargo.toml` (`vendor/xattr`, `vendor/blade-graphics`).

## Source layout: keep files small

Large modules are split into subdirectories using textual `include!` fragments
so every `.rs` file stays at or below **400 lines**:

- A module root (e.g. `provider.rs`) keeps its imports/inner docs and a flat
  list of `include!("provider/..")` lines.
- Feature fragments live in a sibling directory (`provider/`, `apply/`,
  `image_apply/`, `ui/`, `tools/`, etc.) and contain normal items, methods in
  additional `impl Type` blocks, or `impl AppState` blocks.
- Nested `include!` paths are resolved relative to the including file's
  directory. When moving code down one directory level, update relative
  `include_bytes!`/`include_str!` paths with an extra `../`.
- Add a new fragment file and an `include!` line in the owning file instead of
  growing an existing file past ~400 lines.
- Verify with:
  `find crates -name '*.rs' -print0 | xargs -0 wc -l | awk '$1>400 && $2!="total"'`
  (should print nothing).

## Repository map

- `crates/mima-core/src/adapter.rs` — engine detection (`EngineId`).
- `crates/mima-core/src/extract.rs`, `apply.rs` — RPG Maker extraction,
  apply/undo, wrapping integration.
- `crates/mima-core/src/wrap.rs` — RPG Maker dialogue wrapping + WOFF metrics.
- `crates/mima-core/src/guard.rs` — control-code/tag/placeholder validation and
  repairs.
- `crates/mima-core/src/renpy.rs` — Ren'Py `.rpyc`/`.rpa` extraction and
  `tl/mima` pack generation.
- `crates/mima-core/src/kirikiri.rs`, `ksd.rs` — XP3 archives, Protected XP3
  crypto, KAG/TJS extraction/patches, KSD metadata.
- `crates/mima-core/src/tyrano.rs` — TyranoScript `.ks` extraction/apply and
  Electron `app.asar` read/rewrite.
- `crates/mima-core/src/livemaker.rs` — LiveMaker 3 VFF archive read/rewrite,
  `.lsb` `TpWord` dialogue and caption/choice literal extraction/apply.
- `crates/mima-core/src/demo.rs` — ephemeral `mima --demo` RPG Maker MV game
  (dialogue, choices, items, plugin params, bookshelf, OCR menu image);
  generated in `~/.config/Mima/demo-sessions`, cleaned on close/startup
  (including dead-pid sessions from any TMPDIR), no Analytics writes.
- `crates/mima-core/src/images.rs`, `image_apply.rs`, `ocr.rs` — image scan,
  preview/export, OCR, masking, text rendering/apply.
- `crates/mima-core/src/system_check.rs` — Settings → System Check dependency
  probes (bwrap/offline sandbox, umu-run/Proton, launchers, provider health,
  CJK fonts, config writability); Cheats disables sandbox controls with a
  `(disabled: Bubblewrap not found)` note when unavailable.
- `crates/mima-core/src/provider.rs` — provider handler, Ollama/OpenCode/Claude
  backends, token/model/usage structs.
- `crates/mima-core/src/translate.rs` — batched translation, retries, refusal
  splitting, guard application, prompts, analytics events.
- `crates/mima-core/src/analytics.rs` — local JSONL events + hourly/daily/
  weekly/monthly/yearly/all-time aggregation.
- `crates/mima-core/src/savefile.rs`, `nrbf.rs`, `es3_save.rs`,
  `renpy_save.rs`, `openbor_save.rs`, `save_knowledge.rs` — Save Editor
  formats, read/write safety, field explanations.
- `crates/mima-core/src/cheats.rs`, `launcher.rs` — cheat installation and
  Wine/Proton/bwrap game launcher.
- `crates/mima-mcp/src/` — MCP JSON-RPC/HTTP tools; `store.rs` reads app state,
  `jobs.rs` runs translation jobs, `saves.rs` handles save tools.
- `crates/mima-ui/src/main.rs` — GPUI module root (imports + `include!` list);
  feature fragments live under `crates/mima-ui/src/ui/` (settings, analytics,
  cheats, save editor, image panel, render parts, modals, tests).

Topic guides:

- [`.agents/architecture.md`](.agents/architecture.md) — data flow, core/UI/MCP
  architecture, config/cache paths.
- [`.agents/engines.md`](.agents/engines.md) — engine adapters, encryption,
  images, saves, cheats/launcher.
- [`.agents/ai-and-providers.md`](.agents/ai-and-providers.md) — translation,
  OCR, providers, rate limits/denials, analytics.
- [`.agents/ui.md`](.agents/ui.md) — GPUI patterns and common UI pitfalls.
- [`.agents/testing.md`](.agents/testing.md) — testing and verification
  recipes.
- [`.agents/skills/mima-contributor/SKILL.md`](.agents/skills/mima-contributor/SKILL.md) —
  reusable contributor checklist.
- [`PROVIDERS.md`](PROVIDERS.md) — current provider details and how to add one.

## Common task recipes

### Adding or changing an AI provider

Read `PROVIDERS.md` first. In short:
1. Add the `AiProvider` variant/id/label/parse in `provider.rs`.
2. Implement `ProviderBackend` and wire it in `ProviderConfig::handler()`.
3. Add settings fields + UI selector/model/usage handling in `mima-ui`.
4. Parse the same fields in `mima-mcp/src/store.rs`.
5. Add `provider.rs` unit tests + a mock/live verification; rebuild.

### Changing translation behavior

`translate_batch` in `translate.rs` recursively processes chunks. Keep
`BatchOutcome.sent` accounting correct across splits/retries so progress and
ETA don't overshoot. Record analytics through `record_analytics_event`.
Add/adjust unit tests, including a mock HTTP server if testing split/retry
behavior.

### Adding an engine or format

1. Extend `EngineId`/`detect_engine` in `adapter.rs`.
2. Add extraction + apply/undo in core with byte-exact backup tests.
3. Wire UI project opening/apply/undo and MCP `engine_for`/tools if exposed.
4. Add fixtures with temp dirs; never mutate real game files in tests.

### Changing UI

`mima-ui/src/main.rs` is large; follow existing patterns:
- App state is `AppState`; mutations happen in `cx.listener` closures or
  background `cx.spawn` updates.
- Use explicit pixel spacing (`gap(px(12.))`, `p(px(20.))`) for new layouts.
- Scrollable nested lists need their own `UniformListScrollHandle`/scrollbar and
  `on_scroll_wheel` + `cx.stop_propagation()` so they don't scroll the parent.
- Check both light and dark theme colors (`surface()`, `border()`, etc.).
- Rebuild debug/release and run UI tests.

### Adding analytics

Record via `mima_core::analytics::record_analytics_event` with `operation`,
`project_*`, `provider`, `model`, `strings`/`images`, and `tokens` +
`tokens_estimated`. Aggregation belongs in `analytics.rs` with tests. Never
send events over the network.

## Final checks before replying

- `git diff --check`
- relevant tests (`cargo test --workspace`, or targeted if quick)
- debug/release build if binaries are expected
- summarize what changed and note restart if Mima was already running
- mention any caveats/estimates (e.g. OpenCode stateless token estimates)

<!-- br-agent-instructions-v1 -->

---

## Beads Workflow Integration

This project uses [beads_rust](https://github.com/Dicklesworthstone/beads_rust) (`br`/`bd`) for issue tracking. Issues are stored in `.beads/` and tracked in git.

### Essential Commands

```bash
# View ready issues (open, unblocked, not deferred)
br ready              # or: bd ready

# List and search
br list --status=open # All open issues
br show <id>          # Full issue details with dependencies
br search "keyword"   # Full-text search

# Create and update
br create --title="..." --description="..." --type=task --priority=2
br update <id> --status=in_progress
br close <id> --reason="Completed"
br close <id1> <id2>  # Close multiple issues at once

# Sync with git
br sync --flush-only  # Export DB to JSONL
br sync --status      # Check sync status
```

### Workflow Pattern

1. **Start**: Run `br ready` to find actionable work
2. **Claim**: Use `br update <id> --status=in_progress`
3. **Work**: Implement the task
4. **Complete**: Use `br close <id>`
5. **Sync**: Always run `br sync --flush-only` at session end

### Key Concepts

- **Dependencies**: Issues can block other issues. `br ready` shows only open, unblocked work.
- **Priority**: P0=critical, P1=high, P2=medium, P3=low, P4=backlog (use numbers 0-4, not words)
- **Types**: task, bug, feature, epic, chore, docs, question
- **Blocking**: `br dep add <issue> <depends-on>` to add dependencies

### Session Protocol

**Before ending any session, run this checklist:**

```bash
git status              # Check what changed
git add <files>         # Stage code changes
br sync --flush-only    # Export beads changes to JSONL
git commit -m "..."     # Commit everything
git push                # Push to remote
```

### Best Practices

- Check `br ready` at session start to find available work
- Update status as you work (in_progress → closed)
- Create new issues with `br create` when you discover tasks
- Use descriptive titles and set appropriate priority/type
- Always sync before ending session

<!-- end-br-agent-instructions -->
