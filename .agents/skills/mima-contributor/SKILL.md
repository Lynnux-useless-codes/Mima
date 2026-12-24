---
name: mima-contributor
description: Contributing to Mima, the Rust+GPUI game translation suite. Use when implementing features/fixes in this repository, touching engine adapters, providers, OCR/images, saves, MCP, analytics, or GPUI UI.
---

# Mima contributor workflow

When working in this repository:

1. **Read the guides first**
   - `AGENTS.md` — non-negotiable invariants and repo map.
   - The relevant `.agents/` topic file:
     - architecture / data flow → `.agents/architecture.md`
     - RPG Maker/Ren'Py/KiriKiri/images/saves/cheats → `.agents/engines.md`
     - providers/translation/OCR/analytics/MCP jobs → `.agents/ai-and-providers.md`
     - GPUI UI → `.agents/ui.md`
     - tests/verification → `.agents/testing.md`
   - Adding or changing a provider → also `PROVIDERS.md`.
2. **Check the working tree** (`git status`) and preserve unrelated edits. Read
   the current implementation around your change before patching.
3. **Protect user/game data**
   - Extract/preview/scan are read-only; apply/write actions back up originals
     and support byte-exact Undo.
   - Preserve control codes/tags/placeholders and encrypted archive/image
     wrappers (Protected XP3, RPG Maker encrypted images, TLG).
   - Never add unauthorised network calls; one active AI provider only;
     analytics stay in `~/.config/Mima/analytics.jsonl`.
4. **Implement in the right crate**
   - Core logic/protocols/formats → `crates/mima-core` + unit tests.
   - Desktop UI → `crates/mima-ui/src/ui/` fragments included from `main.rs`,
     following `cx.spawn` / `cx.listener` / explicit spacing / nested-scroll patterns.
   - MCP exposure → `crates/mima-mcp` (+ settings parsing in `store.rs`).
   - Keep files <=400 lines: add a new feature fragment under the module's
     subdirectory + `include!("...")` line (see `AGENTS.md` source layout).
5. **Handle AI errors correctly**
   - Rate limit/quota/auth/connection → abort with real error (and retry time);
     never split batches or report as denied.
   - Actual content/moderation refusal → split batch recursively; translate
     allowed strings; mark/provide toast with source preview for denied ones.
   - Vision unsupported → toast “Current model doesn't have vision…”; image
     OCR uses deny-all tools for OpenCode sessions.
   - Analytics tokens: exact where provider reports (`UsageTokens`,
     `estimated: false`), estimates clearly marked otherwise.
6. **Handle missing local dependencies**
   - Cheats offline/sandbox launch requires Bubblewrap (`bwrap`); missing tools
     must show disabled controls/notes such as
     `(disabled: Bubblewrap not found)` instead of failing cryptically.
   - System Check (`mima-core/src/system_check.rs` + Settings → System Check)
     reports launcher/provider/font/storage dependencies with fix hints; keep
     provider health checks user-triggered there.
7. **Test with the Nix shell**
   - `nix develop --command cargo test --workspace`
   - `nix develop --command cargo check --workspace --all-targets`
   - Add unit tests (mock HTTP server for provider flows, temp dirs for files).
   - Clean up temp/manual tests and debug artifacts.
8. **Finish**
   - `git diff --check`
   - Rebuild debug + release when the user expects binaries:
     `nix develop --command cargo build --workspace` and
     `nix develop --command cargo build --release --workspace`
   - Reply with concise summary, tests run, and note that Mima must be
     restarted to load rebuilt binaries.
