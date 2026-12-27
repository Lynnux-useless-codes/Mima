# AI, providers, translation and analytics

## Provider layer

Read [`../../PROVIDERS.md`](../../PROVIDERS.md) for current Ollama/OpenCode/Claude
details and the full add-provider guide.

Key points:
- `ProviderConfig` holds raw settings; `ProviderConfig::handler()` resolves the
  active provider into `ProviderHandler { provider, endpoint, model, backend }`.
- `ProviderBackend` implements `health`, `list_models`, `require_vision`,
  `chat_text`, `chat_image`, optional `usage`.
- Translation/OCR/providers never call a second backend. UI/MCP pick one
  active provider; the current provider is saved in `settings.json`.
- `ProviderReply` returns `text`, `UsageTokens`, and `estimated`. Ollama reads
  `prompt_eval_count`/`eval_count`; OpenCode stateless text calls estimate
  tokens (`estimated: true`); OpenCode session OCR returns exact message tokens;
  Claude `/v1/messages` returns exact input/output/cache tokens.
- Claude uses Anthropic's Messages API (`x-api-key` + `anthropic-version`,
  default base URL `https://api.anthropic.com`), models from `/v1/models`
  (tier `claude`), `stop_reason: "refusal"` / content-policy errors mapped to
  `ProviderContentDenial`, and HTTP 429 mapped to `Claude rate limit: ...`.
  No plan-usage API; Settings hides the usage panel. `temperature` is omitted
  from `/v1/messages` because newer Claude models reject it as deprecated.
- OpenCode models use canonical `providerID/modelID`; `opencode-go` -> Go,
  Ollama -> Local. OpenCode `opencode/*` free models are CLI-app only and not
  callable via the API/server, so they are filtered from list_models and
  rejected by parse_model_ref with a clear CLI-only error. OpenCode usage
  panel reads Go allowance meters (`/api/experimental/usage/limits`, fallback
  `/zen/go/v1/usage` using stored `opencode-go` credential) and local session
  token totals (`/api/experimental/session/stats`). If Go reports
  rate-limited, string translation preflight blocks starting and shows reset
  time.
- OpenCode local service auto-discovery: `~/.local/state/opencode/service.json`
  (URL + password; HTTP Basic username `opencode`). Custom URL/password can be
  set in Settings.
- Claude uses Anthropic `/v1/messages` (`x-api-key`, `anthropic-version`,
  omits deprecated `temperature`), paginated `/v1/models`, exact token/cache
  counts, vision image blocks and `stop_reason: "refusal"`/content-policy
  denial handling.
- Settings → System Check runs the active backend's `health()` plus a model
  check on demand (background); it does not call other providers or add
  background calls beyond existing user-triggered/footer health checks.

## Translation pipeline (`translate.rs`)

- `TranslateOptions` carries provider config, languages, instruction, glossary,
  engine, prompt override, think, analytics project/operation attribution.
- `translate_batch` splits items into batches (`batch_size`), pauses/cancels
  cooperatively between requests, calls `chat_text_reply`, parses JSON answer
  (`{"t": {"<id>": "<translation>"}}`, with lenient fallback scanner), applies
  `guard::enforce`, KiriKiri tag repair, and emits `BatchOutcome`:
  - `results`, `failed_ids`, `denied`, `error`, `sent`.
  - `sent` must sum to unique processed items across retries/splits (ETA and
    MCP progress rely on it).
- **Error classification**:
  - `ProviderUnreachable` (connect/timeout) -> abort run and mark provider
    offline in UI.
  - Rate-limit/usage-limit/quota/429 -> abort immediately with real error
    message; never split or mark denied. OpenCode messages are formatted as
    `OpenCode rate limit: ... (retry in ...)`; non-OpenCode batch failures carry
    `BatchOutcome.error` so the final toast shows the real reason instead of
    “no usable result.”
  - Content policy/moderation/refusal -> `ProviderContentDenial`; batches with
    >1 item split recursively so allowed strings translate; single refused item
    becomes `DeniedTranslation` with reason, UI toast previews source text and
    marks `s.problems = ["provider denied: ..."]`; MCP counts `denied`.
  - Missing/empty item in a valid JSON response -> retried via recursive split;
    single item still missing -> denied “provider returned no translation”.
    Non-denial generic errors retry once then emit `failed_ids` + `error`.
  - Be careful with keyword lists: `utm_medium=refusal` in OpenCode's
    free-limit URL (seen in older/CLI-only responses) previously matched a
    denial keyword; rate-limit checks must come first and denial matching
    should stay specific.
- Analytics recording happens per provider response (tokens + translated count)
  via `record_translate_analytics`; batch splits record each request/sub-result.

## Prompts and guard

- Default prompts in `translate.rs`: RPG Maker, KiriKiri, Ren'Py, TyranoScript,
  LiveMaker, Artemis, generic and image-text. Prompt overrides live in `~/.config/Mima/prompts/`; user edits
  win. Preserve placeholders `{{SOURCE_LANG}}`, `{{TARGET_LANG}}`,
  `{{PRONOUN_RULES}}`, `{{INSTRUCTION}}`, `{{GLOSSARY}}`.
- `CORE_PRONOUN_RULES` in `translate/06_pronoun_rules.rs` is substituted for
  `{{PRONOUN_RULES}}` and automatically appended to older prompt overrides that
  do not contain that placeholder (unless they already include a
  `Pronouns and perspective:` block). It prevents speaker/addressee swaps
  (`you` ↔ `I`), invented genders (`he`/`she`), and perspective drift.
- `TranslateItem` may carry `speaker`, `before`, and `after` context fields;
  `translate_items_for_indices` builds them from table order (one same-file
  neighbor each side, clipped) for every engine. Artemis `.ast` and Tyrano `#`
  speaker lines populate `GameString.speaker`; other engines currently rely on
  neighbor context. Cache schema version 18 includes speaker metadata.
- `translate/08_review.rs` adds deterministic pronoun/person/gender suspect
  flags, `pronoun_suspect_indices`, and a context-aware `review_pronoun_items`
  QA pass (operation `pronoun_review`). The Translation header shows
  **Pronoun QA · N** to review machine-translated suspects; individual lines
  have a context-menu **Check pronouns/perspective** action. Batching prefers
  same-file scene boundaries when reasonable.
- The Glossary view lists detected **Dialogue characters** (from
  `GameString.speaker`) as clickable chips that open the glossary editor
  prefilled for adding gender/relations/notes.
- `GlossaryEntry` supports optional `gender`, `relations` (array, or a
  comma-separated string via `relation` alias), and `note` fields, editable in
  the Glossary view. Metadata-bearing entries are included in relevant prompt
  batches even when the name is not in the current text; `prompt_line()` renders
  them as `- source → target (gender: …; relations: …; note: …)`. Plain
  XLibrary-style `source`/`target` entries remain compatible.
- `guard.rs` enforces keep tokens/control codes/placeholders/tags/whitespace
  and performs safe repairs; problems are stored per string. Don't weaken guard
  rules to make tests pass.
- Image text uses `DEFAULT_IMAGE_TEXT_PROMPT`/`prompts/image_text.txt` and
  `EngineId::Unsupported` so brackets are ordinary text, unlike KAG tags.

## OCR (`ocr.rs`)

- Requires `ProviderConfig::require_vision()`; errors containing
  “does not support vision” / “does not support image input” map to the UI toast
  “Current model doesn't have vision — choose a vision-capable model in
  Settings to read images.”
- OpenCode vision uses temporary session + deny-all tool permissions + image
  data URL + `/wait` + message read + delete session.
- OCR options carry project attribution and record `operation: "ocr"` token
  events per request. Refinement/crop passes are separate events.

## Save explanations (`save_knowledge.rs`)

- Builds bounded fact batches from saves + notes; calls active provider
  `chat_text_reply`; validates grounding/confidence; persists meanings per
  normalized key in `saves.jsonl`; records `operation: "save_explain"` tokens.

## Analytics (`analytics.rs`)

- Event JSONL fields: `ts` (ms), `operation`, `strings`, `images`, `tokens`
  (`input/output/reasoning/cache_read/cache_write`), `tokens_estimated`,
  `project_id/name/path`, `provider`, `model`.
- Written only when `analytics_enabled` (default true); local file
  `~/.config/Mima/analytics.jsonl`; cleared via Settings → Storage.
- `build_report(events, period, project_filter, now_ms)` aggregates into
  `AnalyticsReport { buckets, totals, models, operations }`; periods: Hourly
  (24h), Daily (30d), Weekly (12w Monday-based), Monthly (12m), Yearly (all
  years), AllTime. Local timezone is used via `libc::localtime_r` (UTC fallback).
- `project_analytics(events, period, now_ms)` builds project table ignoring the
  current project filter. UI charts use `buckets`; details table shows only
  non-zero buckets; projects/models tables show tokens with input blue / output
  green bars. `tokens_estimated` is shown as a note when estimates exist.
- Recording points: translation batches (UI + MCP), image text, OCR requests,
  image applies (count images), save explanations. UI Analytics tab reloads
  events on entry/refresh; Settings toggle updates `settings.json` and core
  `analytics_enabled()` checks it per write.

## MCP jobs (`mima-mcp/src/jobs.rs`)

- Reads provider/model/languages/style from app settings; applies project
  overrides; one job at a time protected by project lock; writes cache after
  every batch; status snapshot includes total/processed/translated/failed/
  denied/problems/failed_keys/message; cancel is cooperative between batches.
- UI polls shared lock/job status to show external/MCP job progress/cancel.
