# Testing and verification

## Environment

Always use the Nix dev shell; plain shell lacks OpenSSL/pkg-config/GTK/Vulkan
headers/libs:

```sh
nix develop --command cargo test --workspace
nix develop --command cargo test -p mima-core
nix develop --command cargo test -p mima-mcp
nix develop --command cargo test -p mima-ui
nix develop --command cargo check --workspace --all-targets
nix develop --command cargo build --workspace
nix develop --command cargo build --release --workspace
```

CI runs core tests and `cargo check --workspace --all-targets`.

Line-count guard (must print nothing):

```sh
find crates -name '*.rs' -print0 | xargs -0 wc -l | awk '$1>400 && $2!="total"'
```

Large modules use `include!` fragments under sibling directories; keep new
code in <=400-line fragments.

## Test locations

- Core module tests live inline in `crates/mima-core/src/*.rs` (`#[cfg(test)]`).
- MCP tests in `crates/mima-mcp/src/` (store/tools/saves/http).
- UI tests at the bottom of `crates/mima-ui/src/main.rs`.
- Tests must not touch the user's real `~/.config/Mima`, saves, or games.
  Use `std::env::temp_dir()` unique dirs and clean up.
- Some existing tests use fixed fixture paths under `/tmp/opencode/`; follow
  existing guarded patterns (`if path.is_file() { ... }` or ignore if absent).

## Patterns worth copying

- **Mock provider HTTP server** (`translate::tests::splits_batches_when_provider_denies_one_string`):
  binds `127.0.0.1:0`, reads JSON request body, returns 400 with moderation
  text when a batch contains `BAD`, otherwise returns valid Ollama-shaped
  `{"message":{"content":"{\"t\":...}"},"prompt_eval_count":12,"eval_count":4}`.
  Drives `translate_batch` and asserts recursive split yields 3 results +
  1 denied + `sent == 4`. Use this style to test provider error/retry/split
  logic without external services.
- **Analytics aggregation** tests in `analytics.rs` construct synthetic events
  at `now - offsets` and assert totals/buckets/models/projects/estimated flags.
- **Provider tests** cover model ref parsing, vision capability JSON shapes,
  Go usage meter/reset parsing, serde ids, handler dispatch, and a mock Claude
  HTTP server (health/models/text/OCR tokens, 429 retry, refusal).
- **Byte-exact round-trip tests** exist for game/save formats (XP3, NRBF, ES3,
  Ren'Py saves, KiriKiri KSD, images/TLG, etc.). Extend real/synthetic fixtures
  when changing serialization, always asserting preserved bytes/offsets.
- **UI tests** cover pure helpers (settings migration, line edit, save browser
  scanning, filters, path resolution). Avoid requiring a display for tests.

## Manual verification expectations

- Prefer temp copies for real-game checks; never mutate the user's game unless
  they explicitly asked for that action. Full backups/undo must remain intact.
- For provider/OCR changes: verify health, model listing, translation error
  shapes (rate limit vs content denial), and vision checks. Live OpenCode
  tests can run against the local server (`~/.local/state/opencode/service.json`)
  but do not hard-code keys or leave live tests ignored in the repo.
  - OpenCode `opencode/*` free models are CLI-app only and unavailable through
    the API/server; Mima filters them from the model list and rejects them with
    a CLI-only error. Older free-limit responses could return a 502 wrapping
    `ProviderRequestError` with inner `status: 429`, `reason: "rate_limit"`,
    `retryAfterMs`, and an `opencode.ai` URL containing `utm_medium=refusal`.
    That is a rate limit, not a content denial.
- `mima --demo` loads a temporary synthetic RPG Maker MV game (Japanese text +
  one text-baked PNG image); files, cache, translations and project entry are
  removed on close and Analytics recording is suppressed. Try it with a real
  provider.
- System Check (`crates/mima-core/src/system_check.rs`) probes local tools
  (`bwrap` probe, `umu-run`, Proton, `sh`, `python3`, `hyprctl`, `fc-list`,
  `fc-match`, config write) and the active provider; tests avoid touching real
  config by passing temp dirs to `check_dir_writable`.
- For analytics/UI changes: check both empty and populated data, dark/light
  themes, provider filters, token filters, project filtering, nested scroll
  behavior, and empty states.
- Before finishing: `git diff --check`, run affected tests (or full workspace),
  rebuild debug/release when the user uses binaries, and mention restart.

## Release / artifact hygiene

`.github/workflows/release.yml` runs on `v*` tag pushes or manual workflow
dispatch (entering a `v...` tag). It installs Ubuntu build dependencies, runs
`cargo test -p mima-core --locked`, builds the workspace in release mode, and
publishes a GitHub Release with `mima-<tag>-linux-x86_64.tar.gz` (including
`mima`, `mima-mcp`, README, LICENSE, PROVIDERS.md) and `SHA256SUMS`.
Local/CI `.github/workflows/ci.yml` tests/checks on `Main`, `main`, `master`
branches and pull requests.

When packaging or producing clean game folders, exclude:
- `.mima/` directories and temporary Mima files
- saves and logs
- QA/debug cheats or launch helper files added only for testing
- invalidated `.sig` files (Mima does not regenerate KiriKiri `.sig`)

Do not discard unrelated pre-existing working-tree edits.
