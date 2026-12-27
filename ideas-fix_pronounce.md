# Ideas: fixing pronoun / person / gender drift in translations

Status: backlog idea note for later implementation.

## Problem

Translation runs sometimes produce:

- `she` ↔ `he` swaps
- `you` → `I` / `I` → `you` swaps
- narrator perspective changes between lines or batches
- names/pronouns inconsistent across scenes

Typical examples from Japanese visual novels:

- Japanese omits subjects constantly: 彼女/彼 and あなた/君 may be absent from the
  immediate line and only inferable from the speaker or surrounding dialogue.
- Mima currently sends mostly isolated strings to the model. The model sees
  `text`, `keep`, and `fix`, but not reliably:
  - who is speaking,
  - who is being addressed,
  - the speaker's gender/pronoun,
  - the previous/next lines,
  - whether the scene is first-person narration or quoted dialogue.
- Once the model guesses a pronoun for one line, another batch can guess the
  opposite, causing visible drift.
- Artemis currently appends unique speaker names near the end of the string
  table, so a batch of dialogue lines usually has no speaker name in it.
- When a batch is split after a content denial, retranslation can happen with
  even less context than the original batch.

This is mostly a **context and consistency problem**, not only a model-quality
problem.

## Goals

- Minimize accidental pronoun gender changes (`he`/`she`).
- Prevent speaker/addressee swaps (`you` ↔ `I`).
- Keep narration perspective and character pronouns consistent across batches.
- Prefer neutral/rephrased wording when Japanese omits gender/subject and the
  target language requires one.
- Keep existing caches/glossaries/project files backward compatible.

## Ideas

### 1. Add pronoun / perspective rules to every default prompt

Cheap, immediate, no schema changes. Add a shared rules block to all default
prompts (`crates/mima-core/src/translate/01_translateitem.rs` and
`crates/mima-core/src/translate/05_artemis_prompt.rs`).

Draft wording:

```text
Pronouns and perspective:
- Never swap speaker and addressee. In dialogue, first-person expressions
  (私/僕/俺/わたし) mean "I/me", and second-person expressions
  (あなた/君/お前) mean "you". Never translate あなた/君 as "I".
- Do not invent a gender in English just because Japanese omitted the subject.
  Only use "he/him" or "she/her" when the speaker/context/notes/glossary
  establish it. If gender is unknown, repeat the character's name, use neutral
  wording, or rephrase instead of guessing.
- Japanese often drops subjects. Add a subject only when the target language
  requires one, and take it from the speaker/context, not from a guess.
- Keep the narration perspective consistent: first-person narration stays
  first-person; quoted dialogue belongs to the speaker, not the narrator.
- If context gives a speaker name, that character is the "I/me" in their quoted
  dialogue and the other person is "you".
- If a previous/next line or character note establishes a character's gender
  or pronoun, keep it consistent for this line.
```

Important: users may already have old prompt override files in
`~/.config/Mima/prompts/`. Either:

- append the built-in core constraints at runtime even when a user override is
  loaded, or
- add a prompt-version marker/migration that refreshes only the core rules
  while preserving user edits.

### 2. Send speaker + neighboring dialogue context

Largest practical improvement. Extend `TranslateItem` with optional fields
(`crates/mima-core/src/translate/01_translateitem.rs`):

```rust
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct TranslateItem {
    pub id: String,
    pub text: String,
    pub keep: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fix: Vec<String>,
    /// Display name of the speaker for dialogue lines, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// Short neighboring source lines for disambiguation, not to be translated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
}
```

Example request item:

```json
{
  "id": "123",
  "text": "「そんなことないよ」",
  "speaker": "絢音",
  "before": ["祐亮: 「今日はありがとう」"],
  "after": ["祐亮: 「また明日」"],
  "keep": []
}
```

The model translates only `text`, but uses `speaker`/`before`/`after` for
disambiguation. Keep context attached when `process_chunk` recursively splits a
batch after a provider denial.

Token budget:

- 1–2 previous/next lines max.
- Clip each context line to ~120–180 characters.
- Skip context for non-dialogue/UI strings where it adds noise.
- Possibly make it a setting (`Translation → dialogue context`) enabled by
  default.

Where to source metadata:

- **Artemis `.ast`** (`crates/mima-core/src/artemis/03_scripts.rs`,
  `04_extract.rs`): pair every `text.[n]` entry with its
  `name={name="..."}` and ordered neighbors.
- **TyranoScript**: `jname`/speaker aliases and adjacent scenario lines.
- **Ren'Py**: Character names and neighboring dialogue.
- **KiriKiri**: speaker tags/neighboring message lines.
- **RPG Maker / LiveMaker**: start with neighboring lines if speaker isn't
  available directly; add speaker extraction later where practical.

Maybe add optional `speaker: Option<String>` to `GameString` (with
`#[serde(default, skip_serializing_if = "Option::is_none")]`) so the cache can
store it, bump `CACHE_VERSION`, and derive neighbors from the string table at
translation time. Keep old caches readable.

All translation item builders must pass these fields:

- UI `crates/mima-ui/src/ui/38_retranslate_file.rs`
- UI `crates/mima-ui/src/ui/46_translate_image_text_indices.rs`
- UI `crates/mima-ui/src/ui/64_textfiles.rs`
- MCP `crates/mima-mcp/src/jobs/01_current.rs`

### 3. Per-project character / pronoun notes

**Partially implemented:** glossary entries now have optional `gender`,
`relations` (also accepts singular `relation` string or array), and `note`
fields, with an Add/Edit modal in the Glossary view. `prompt_line()` renders
metadata for the model and metadata-bearing entries are included even when the
name is not in the current string batch. A free-form project-level notes field
is still a possible future addition.

Add a free-form "Story / Character notes" field in Project Settings →
Translation, stored in the project entry (serde default so old projects load),
and exposed through MCP project tools.

Example:

```text
Narrator: male university student, first-person "I".
Ayane: female, "she/her"; narrator's love interest.
Ayane's mother: female, "she/her".
```

Inject this into the prompt alongside the glossary (e.g. `{{NOTES}}` in prompt
templates, or append as an instruction block).

Nice follow-up: list names detected as speakers (Artemis already extracts a
deduplicated speaker list) with optional gender/pronoun fields so users can fill
them in once.

Could also extend `GlossaryEntry` with optional metadata fields
(implemented as optional `gender`, `relations`, and `note`; the prompt renders
them in parentheses after `source → target`):

```rust
pub struct GlossaryEntry {
    pub source: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>, // or pronouns/note
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
```

Keep the existing glossary JSON shape compatible (extra fields optional,
existing imports still work).

### 4. Scene-aware batching and ordering

Current behavior:

- `BATCH_SIZE = 15` (`crates/mima-core/src/translate/03_translate_batch.rs`).
- Strings are batched in extraction/table order.
- Names can be separated from dialogue (especially Artemis unique names).

Improvements:

- Keep dialogue entries in scene/file order with speaker metadata.
- Prefer natural file/scene boundaries when chunking.
- Ensure names/speaker entries are not randomly mixed into unrelated UI batches.
- Include a compact scene header if useful: current file/label, speaker,
  previous/next lines.
- Make sure refusal splitting preserves context on every sub-item.

### 5. Consistency QA / suspect flags

Add cheap deterministic checks and populate `TranslationResult.problems` (or a
new QA flag) so the UI highlights suspicious lines instead of silently
accepting them.

Ideas (be careful about false positives):

- Source explicitly has `彼女` but English translation has only `he/him/his` and
  no `she/her` → flag `possible pronoun drift`.
- Source explicitly has `彼` but translation has only `she/her` → flag.
- Source has explicit second-person (`あなた/君/お前`) but translation uses
  `I/me` as subject → flag.
- Speaker has a known gender/pronoun note but the translated first-person
  clause uses conflicting gender agreement (language-specific).
- Dialogue source has no first-person pronoun but translation starts with
  `I ...` → suspect flag (needs manual review, not automatic rewrite).
- Maybe expose a "Review pronoun suspects" filter/button in the UI.

Optional LLM review pass for flagged/ambiguous lines:

- Input: source, current translation, speaker, character notes, surrounding
  scene lines.
- Prompt: "Fix only person, gender, speaker/addressee, and perspective
  mistakes. Return unchanged if correct."
- Run only when enabled or only on flagged dialogue lines to limit cost.

### 6. Character/name consistency table

Goal: keep character voices, names, and pronouns consistent across long games.

- Optional glossary fields for character metadata: gender/pronouns, narration
  style, display name, relationship/role.
- Inject a compact "Characters" block into the prompt.
- Learn from human-edited translations where an exact character name is mapped
  to a target display name; don't overwrite curated notes automatically.
- Consider a project-level character list built from extracted speaker names.

## Recommended implementation order

### Phase 1 — quick win

- [x] Add pronoun/perspective rules to all default prompts.
- [x] Add prompt override migration/appended core rules.
- [x] Glossary metadata (`gender`, `relations`, `note`) + editor UI and prompt
      formatting (implemented as part of character grounding).
- [x] Add optional `speaker`, `before`, `after` to `TranslateItem` and request
      JSON.
- [x] Populate neighbors from string table order in UI/MCP item builders.
- [x] Specifically attach speaker names for Artemis `.ast` dialogue (and Tyrano
      `#` speaker lines).
- [x] Add tests for serialization and batch splitting preserving context.

Note: neighbor context (`before`/`after`) is engine-agnostic and works for every
engine from string-table order. Explicit `speaker` extraction starts with
Artemis `.ast` and Tyrano `#` lines; other engines fall back to neighbor context
until engine-specific speaker extraction is added.

### Phase 2 — stronger grounding

- [ ] Add per-project character/pronoun notes field + UI + MCP + prompt
      injection.
- [x] Store optional speaker metadata in `GameString` / cache (with
      `CACHE_VERSION` bump and backward-compatible merge).
- [ ] Add speaker extraction for other engines where practical.
- [ ] Add explicit-pronoun suspect checks as `problems` flags.

### Phase 3 — polish

- [ ] Optional context-aware review pass for flagged lines.
- [ ] Character list / gender/pronoun editor in project settings or glossary.
- [ ] Scene-aware chunk boundaries.
- [ ] Review UI for suspect lines.

## Tests / evaluation

Create a small regression set of ambiguous Japanese lines, e.g.:

- explicit `彼女` / `彼`
- explicit `あなた` / `君` / `お前`
- omitted subject with male/female speaker
- first-person narration vs quoted dialogue
- adult/intimate scenes where pronouns and speaker are easy to mix up
- previous/next line context needed to resolve who "they" is

Measure on a couple of models/providers:

- pronoun gender swap rate,
- `I`/`you` person swap rate,
- consistency across the same character's lines,
- false-positive rate of suspect flags.

## Relevant code locations

- `crates/mima-core/src/translate/01_translateitem.rs` — item/prompt/options
- `crates/mima-core/src/translate/03_translate_batch.rs` — batching/request JSON
- `crates/mima-core/src/translate/02_provider_denial_reason.rs` — result
  processing/guard
- `crates/mima-core/src/model.rs` — `GameString`/`StringTable`
- `crates/mima-core/src/artemis/` — Artemis `.ast` speaker pairing/context
- `crates/mima-core/src/glossary.rs` — glossary metadata/import
- `crates/mima-ui/src/ui/38_retranslate_file.rs` — UI item builder
- `crates/mima-ui/src/ui/46_translate_image_text_indices.rs` — image text item
  builder
- `crates/mima-ui/src/ui/64_textfiles.rs` — text-document translation item
  builder
- `crates/mima-mcp/src/jobs/01_current.rs` — MCP item builder
- `crates/mima-ui/src/ui/57_menu_item_inner.rs` — seeded prompt files
- `~/.config/Mima/prompts/*.txt` — user-editable prompt overrides
