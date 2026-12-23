# AI Providers

Mima uses **one active AI provider at a time**. Every AI feature goes through
the provider handler in `crates/mima-core/src/provider.rs`:

- string translation batches
- image OCR
- image-text translation
- save-field explanations
- MCP translation jobs

The active provider is selected in **Settings → AI Provider** and stored in
`~/.config/Mima/settings.json`. Only that backend is contacted; nothing is sent
to other providers.

## Current providers

### Ollama

Local HTTP server (`http://127.0.0.1:11434` by default).

- **Settings fields**: `ollama_host`, `ollama_port`, `model`
- **Model ids**: Ollama model names such as `gemma4:12b`
- **Health**: `GET /api/version` (lightweight, not `/api/tags`)
- **Models**: `GET /api/tags`; vision support verified per model with
  `POST /api/show`
- **Text**: `POST /api/chat`; token counts are read from
  `prompt_eval_count` / `eval_count`
- **Images**: `POST /api/chat` with inline base64 image
- **Usage limits**: none / local; usage panel is only shown for OpenCode
- **Tier badge**: `Local`

### OpenCode

Uses an OpenCode server (local background service or custom URL).

- **Settings fields**:
  - `opencode_url` — empty means auto-discover
    `~/.local/state/opencode/service.json`
  - `opencode_password` — empty means read the password from that local
    service file; auth is HTTP Basic with username `opencode`
  - `opencode_model` — canonical `providerID/modelID`, e.g.
    `opencode-go/deepseek-v4.1-flash` (free `opencode/*` models are rejected
    because they are CLI-app only and unavailable via the API/server)
- **Health**: `GET /api/info`
- **Models**: `GET /api/model`; maps `providerID/modelID` to tier badges:
  - `opencode-go` → **Go** (OpenCode Go subscription models, priced per 1M
    tokens)
  - `opencode` → free models are CLI-app only and not callable via the API,
    so Mima filters them out of the list and rejects `opencode/*` refs with a
    clear CLI-only error.
- **Text**: `POST /api/experimental/generate/text` (stateless). OpenCode does
  not return token usage from this endpoint, so Mima records a token estimate
  flagged `tokens_estimated: true`.
- **Images**: temporary `POST /api/session` with **deny-all tool permissions**,
  `POST /api/session/{id}/prompt` with a data-URL image,
  `POST /api/experimental/session/{id}/wait`, read assistant text/tokens from
  `/api/session/{id}/message`, then delete the session. Session tokens are
  exact.
- **Vision check**: model must have `"image"` in `capabilities.input`.
- **Usage/limits** (`ProviderUsage`):
  - Go rolling/weekly/monthly meters from
    `GET /api/experimental/usage/limits`, with a fallback direct call to the
    OpenCode Go gateway `/zen/go/v1/usage` using the stored `opencode-go`
    credential from `GET /api/credential`.
  - Local session token totals from `GET /api/experimental/session/stats`.
  - Go usage requires an OpenCode Go subscription/credential; missing meters
    include a note explaining that free `opencode/*` models are CLI-only.
- **Rate limits**: provider errors whose body has `reason: "rate_limit"` or
  status 429 are surfaced as `OpenCode rate limit: ... (retry in ...)` and stop
  the run instead of being treated as content denials.

### Claude

Direct Anthropic Messages API (`https://api.anthropic.com` by default).

- **Settings fields**:
  - `claude_url` — API base URL; empty defaults to `https://api.anthropic.com`
  - `claude_api_key` — Anthropic API key sent as `x-api-key` (stored in
    `settings.json`)
  - `claude_model` — model id, e.g. `claude-sonnet-4-5`
- **Health**: `GET /v1/models?limit=1` with `x-api-key` and
  `anthropic-version: 2023-06-01`
- **Models**: paginated `GET /v1/models`; vision support is enabled for
  Claude 3+ models (`claude-2*`/`claude-instant*` rejected for images)
- **Text**: `POST /v1/messages` (omits `temperature`, which newer Claude models
  reject as deprecated); exact `input_tokens`, `output_tokens`,
  `cache_read_input_tokens` and `cache_creation_input_tokens` are returned in
  `ProviderReply.tokens` (`estimated: false`)
- **Images**: `POST /v1/messages` with base64 PNG image content blocks; token
  usage is exact
- **Usage limits**: no plan-meter API; the Settings usage panel is hidden and
  token usage is tracked locally in Analytics
- **Errors**:
  - 401 / empty key -> clear authentication message
  - 429 -> `Claude rate limit: ... (retry in ...)` using `Retry-After` when
    present; stops the run before splitting batches
  - Content policy refusals (HTTP errors or `stop_reason: "refusal"`) include
    the phrase `content policy refusal` so the batch splitter isolates denied
    strings
  - Connection/timeout failures map to `ProviderUnreachable` (`Claude`)

## Provider architecture

`crates/mima-core/src/provider.rs` contains:

| Type | Purpose |
| --- | --- |
| `AiProvider` | Persisted provider id (`ollama`, `opencode`, `claude`) and display label. |
| `ProviderConfig` | Raw selected settings: provider, endpoint, password/key, model. |
| `ProviderHandler` | Resolved active provider with endpoint/model/backend. |
| `ProviderBackend` | Trait each provider implements. |
| `ProviderReply` | Reply text + `UsageTokens` + `estimated` flag. |
| `ProviderModel` | Model id, name, provider, vision support, tier, input/output cost. |
| `ProviderUsage` | Optional plan meters, budgets and token stats for the UI. |
| `ProviderUnreachable` | Connection failure error used to mark the provider offline. |

`ProviderConfig::handler()` is the **single dispatch point** that maps an
`AiProvider` to its backend implementation. Translation, OCR, save explanation,
UI and MCP code all talk to `ProviderHandler`/`ProviderConfig`, never directly
to a provider protocol.

**Settings → System Check** (`mima-core/src/system_check.rs`) calls the active
provider's `health()` and checks that a model is selected; this is only run when
the user opens/refreshes System Check (in the background), not for other
providers.

Current trait surface (`ProviderBackend`):

```rust
fn health(&self) -> Result<String>;
fn list_models(&self) -> Result<Vec<ProviderModel>>;
fn require_vision(&self, model: &str) -> Result<()>;
fn chat_text(
    &self,
    model: &str,
    system: &str,
    user: &str,
    temperature: f32,
    num_predict: u32,
    think: bool,
) -> Result<ProviderReply>;
fn chat_image(
    &self,
    client: &Client,
    model: &str,
    prompt: &str,
    image_bytes: &[u8],
    temperature: f32,
    num_predict: u32,
) -> Result<ProviderReply>;
fn usage(&self, model: &str) -> Result<ProviderUsage> {
    Ok(ProviderUsage::default())
}
```

## Adding a new provider

Adding a provider means adding one enum variant, one backend implementation,
and wiring it into settings/UI metadata. Translation, OCR, save explanation,
analytics and MCP jobs automatically pick it up through the handler.

### 1. Add the provider id

In `crates/mima-core/src/provider.rs`:

- Add a variant to `AiProvider` with a stable serde name, e.g.
  `#[serde(rename = "myprovider")]`.
- Update `AiProvider::id`, `label`, and `parse`.

### 2. Implement `ProviderBackend`

Create a backend struct in `provider.rs` (or a new module) holding its endpoint
and credentials:

- `health` — use a cheap reachability endpoint.
- `list_models` — return canonical model ids (prefer `provider/model` if the
  provider has namespaces), human names, `supports_vision`, `tier`, and prices
  when available.
- `require_vision` — return an error containing
  `does not support vision` or `does not support image input` when the selected
  model cannot read images (the UI maps that to the vision toast).
- `chat_text` — build the system/user messages or prompt, return
  `ProviderReply` with token usage if the API reports it; otherwise mark
  `estimated: true`.
- `chat_image` — send image bytes; never expose untrusted game images/text to
  tools or arbitrary code execution.
- `usage` — optional; return plan meters/budgets/token totals if the provider
  exposes them. Keep it non-fatal where possible.

Map connection/timeout failures to `ProviderUnreachable`. Map content-policy
refusals to errors whose text includes a clear moderation phrase so the batch
splitter can isolate denied strings (see `is_content_denial_message` in
`translate.rs`). Do **not** include rate-limit phrases in denial matching.

### 3. Wire the dispatch

In `ProviderConfig::handler()` add a match arm that resolves the endpoint and
defaults and constructs the backend inside `ProviderHandler`.

### 4. Add settings + UI

In `crates/mima-ui/src/main.rs`:

- Add provider fields to `Settings` and its `Default` implementation (e.g.
  endpoint/key/model).
- Update `Settings::active_model`, `set_active_model`, and
  `provider_config_with_model` for the new provider.
- Add a provider button to the Settings → AI Provider selector.
- Add provider-specific fields/help and model list UI (the current OpenCode
  section is the reference for URL, credentials, usage panel and model badges).
- If the provider exposes usage, render its `ProviderUsage` fields in the
  usage section.
- Add a quick vision metadata check if your provider's model list reports
  `supports_vision`; otherwise the background `require_vision` error toast
  handles it.

### 5. Update MCP settings

In `crates/mima-mcp/src/store.rs`:

- Extend `TranslateSettings`/`translate_settings()` to parse the new provider
  fields from `~/.config/Mima/settings.json`.
- Include provider/model info in `settings_summary()`.
- MCP jobs already pass `settings.ai` into `TranslateOptions` and log local
  analytics.

### 6. Tests and docs

- Add `provider.rs` unit tests for model ref parsing, vision metadata and any
  usage parsing.
- Test a live round-trip manually if possible: health, list models, text
  translation, image OCR, and error/rate-limit messages.
- Update this file and the Settings section of `README.md`.

## Provider integration checklist

- [ ] Stable provider id, label and serde rename.
- [ ] Cheap health endpoint (no model-store scans on every poll).
- [ ] Model list with vision metadata and tier/price hints.
- [ ] `chat_text` returns `ProviderReply` with exact or clearly estimated tokens.
- [ ] `chat_image` safely handles image bytes and preserves token usage.
- [ ] Clear auth/connection/rate-limit errors.
- [ ] Content-policy errors remain distinguishable from rate limits.
- [ ] Optional `usage` data for plan meters/budgets/token stats.
- [ ] Settings fields, selector, model chooser, vision toast.
- [ ] MCP settings parsing.
- [ ] Unit tests + manual verification.
