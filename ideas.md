# Save Editor — Local AI Ideas

Brainstorm for using local Ollama models to improve the Save Editor while keeping it fully usable without AI.

## Guiding principle

**AI is an optional layer on top of a fully deterministic Save Editor.**
AI must never be the thing that parses, validates, or writes save files.

Every AI action should end as a normal, previewable edit (or filter/diff/query) that could have been done manually.

---

## 1. Low-risk, high-payoff ideas

### A. Explain a field / key path

Select a row and open an "Explain" side panel:

- What this key likely represents (`player.gold`, `progression.level`, `mission.entries[3].objectNameId`)
- Whether it looks like a flag, enum, ID, count, timestamp, bitmask, or settings value
- What nearby sibling keys suggest
- Example values and typical ranges

Example: select `personalDiary.unlockedEntries[4]` → "Likely an unlock flag for a diary entry; bools in this array probably correspond to diary IDs."

Important: phrase it as *evidence + confidence*, not as truth. Small local models will guess, so show the actual path and values they're basing it on.

### B. "Explain this save" overview

A compact summary panel at the top of the Save Editor:

- Sections/files and what they seem to contain
- Counts by type (already have this)
- Notable values: highest progression, cash/money-like fields, unlocked counts, suspicious values
- For folders like `Runtime/`, summarize across `missions.json`, `progression.json`, `stats.json`, `diary.json` with clickable links to jump straight to a field

This helps in huge saves (like the 9,500-value one) where the tree is overwhelming.

### C. Semantic search — "where's my money?"

Natural-language search over the loaded file **and the pinned folder**:

- "where is money"
- "relationship level"
- "mission completion flags"
- "anything about the brothel level"
- "strings that look like player names"

Implementation options:

- **No AI needed first:** improve deterministic substring search + aliases, maybe path-aware scoring.
- **With AI:** embeddings index over key paths, file names, string values, and maybe nearby JSON context; local LLM reranks top matches.
- Results show exact file/key/value; clicking opens that file and maybe highlights the row.

This is a great use of the folder tree: search across files in the workspace, not just the current one.

### D. Natural-language → filter

Examples: "Show all floats over 100", "ints that are zero", "keys related to items", "true booleans".

Pipeline:

1. LLM turns the question into a **structured filter plan**.
2. App validates it against the file.
3. UI shows it as editable filter chips (e.g. `type: float`, `value > 100`), so the user can tweak it.
4. Actual filtering runs deterministically.

The deterministic filter UI should also grow numeric comparators (`>`, `<`, `=`, `!=`) anyway — that makes AI translation much safer and is useful without AI.

### E. Save comparison + AI diff summary

The tree already has multiple saves (`AutoSave_1.sav`, `AutoSave_2.sav`, etc.). Add "Compare with current":

- **Deterministic structured diff:** added/removed/changed paths, numeric deltas, formatting ignored.
- **Optional AI summary:** "Gained 250 gold, completed mission 3, relationship with X increased by 2…".
- AI should summarize from the *computed diff* only, never from raw files; the exact diff is always shown below.

Probably one of the most useful features for multi-save folders and works perfectly without AI.

---

## 2. Editing assistants (higher value, more guardrails)

### F. Natural-language edit commands → proposed changes

An "Ask to edit" box:

- "Set gold to 5000"
- "Unlock all diary entries"
- "Max out all relationship values"
- "Set every shop item's price to 1"

The LLM's only job is to propose a **structured change plan** referencing existing key paths. The app:

1. Validates every path exists.
2. Validates types/ranges using existing save parsing.
3. Shows a review table: old → new for each proposed row.
4. User approves selected proposals.
5. Applies them through the existing dirty-row / save / `.bak` pipeline.

If the model invents a key path or isn't sure, the proposal is rejected or flagged for manual selection. No autonomous write access.

### G. Guided presets / recipes

A "Recipes" menu:

- "Max money"
- "Unlock missions"
- "Reset stats"
- Fill in values through a small form, then preview matches

AI could generate a draft recipe from a description, e.g. "all missions marked incomplete", which uses semantic search + path patterns. Then the user saves it as a reusable local preset. Without AI, users can build the same recipes manually.

### H. Batch edits with preview

Even without AI, "edit all matching filtered rows" is powerful:

- Filter: `type: int`, `key contains: level`
- Batch action: set to value / add / multiply / clamp
- Preview every affected row before applying

AI can suggest batch actions from natural language, but the batch engine itself stays deterministic.

---

## 3. Safety / insight ideas

### I. Risk warnings

Flag things that look dangerous to edit:

- Checksum/hash/signature-looking keys
- Version/build fields
- Arrays where removing items might shift indices
- Values that look like enums or bitmasks
- Cross-file references (`objectNameId`, GUIDs)

Deterministic heuristics can do a lot here; AI can add plain-language explanations and confidence. Very useful for saving users from bricking saves.

### J. Anomaly detection

Deterministic scan for:

- `NaN`/infinity, negative counts, absurd integers
- Floats where siblings are ints
- Empty strings, duplicate keys, huge arrays
- Fields changed far outside neighboring values

AI can prioritize and summarize the anomalies: "These 3 fields look suspicious because…". Keep raw findings visible.

### K. Local knowledge / alias learning

If the user repeatedly tags paths:

- `brothelLevelState.cash` → "money"
- `entries[].objectNameId` → "shop item ID"

Store local aliases/notes. Search and explain use them later. This gives a deterministic, user-controlled knowledge layer that AI can consume, and helps avoid hallucinations.

### L. Cross-file reference resolution

In a folder like `Runtime/`, values in one file may refer to IDs/names in another:

- Use other JSON files in the pinned folder as context
- Show likely labels: `objectNameId: 17` → maybe name from another data file
- AI can help map/infer descriptions, but deterministic lookup first

---

## 4. What NOT to do

- Don't let the LLM rewrite/serialize the whole JSON file.
- Don't pass 500KB / 10k fields into context and hope it finds the right key.
- Don't auto-apply AI edits without preview/confirmation.
- Don't make search or editing depend on Ollama being available.
- Don't present guesses as facts — always show the exact key path, old/new value, and where the suggestion came from.
- Don't run AI during animations/typing; queue background requests with cancel + caching.

---

## 5. UI placement ideas

- **File tree sidebar:** add "Search folder…" and right-click / compare actions.
- **Filter bar:** add an "AI" toggle or sparkle button for semantic search / NL filter; when off, it's the normal manual filters.
- **Selected row:** "Explain" button opening a lightweight side panel.
- **Header/command box:** "Ask AI…" for summaries or proposed edit plans, opening a proposal drawer.
- **Settings:** reuse existing Ollama config; toggle "Enable Save Editor AI assistance"; model picker; maybe "embeddings model"; show "Local AI · processing locally".
- **No Ollama:** all AI buttons hidden or disabled with a quiet "Local AI unavailable — manual editing still works" note.

---

## 6. Technical shape

- **Deterministic core:** parse/validate/edit/diff/filter/scan/backup — all reusable without AI.
- **Index:** flatten save + folder into records `{file, path, key, type, value, snippet, modified}`. Cache by file hash + model.
- **LLM tasks with structured output:**
  - Classify/rerank search hits
  - Translate NL → filter AST or edit plan
  - Summarize computed diffs
  - Explain selected key path + adjacent context
- **Validate everything:** key paths must exist; edits go through existing `parse_save_edit`; diffs go through existing flattening; no raw JSON generation accepted.
- **Context limits:** send only the selected key + nearby siblings + top-K search candidates/diff chunks — not the whole save.
- **Local-first:** all requests to local Ollama; cache results; cancel on file switch/new query; avoid blocking file loading.
- **Embeddings optional:** semantic search works best with an embedding model, but LLM reranking over deterministic candidate matches is a decent fallback.

---

## Recommended starting lineup

1. **Deterministic save diff** between tree files (instant value, no AI risk)
2. **Folder-wide semantic/key search** with optional LLM rerank
3. **Field explainer** side panel using nearby keys + sibling files
4. **Natural-language → visible filter** (AI translates; filters stay editable)
5. **Proposal-based AI edits** last, with strict review table

This order gives visible usefulness quickly while keeping manual editing 100% reliable and making the AI parts feel like a helpful assistant rather than an unsafe autopilot.
