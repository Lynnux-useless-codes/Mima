# Engines, images, saves, cheats and launcher

## RPG Maker MV/MZ (`extract.rs`, `apply.rs`, `wrap.rs`, `guard.rs`)

- Detection: `data/System.json` + `js/rpg_core.js` or `js/rmmz_core.js` (also
  under `www/` or `Game/`).
- Extraction covers `data/*.json` (dialogue, choices, actor/class/item/skill/
  state/enemy/weapon/armor names/descriptions, system terms, event/map names,
  generic JSON-pointer pass for remaining human fields), `js/plugins.js`,
  `bookshelf/*.txt`, and opt-in plugin scripts under `js/plugins/**/*.js`.
- Plugin markup must survive: `<NEW:...>`, `<習得可:...>`, `<♥>`, etc. and
  MPP_ChoiceEX `if(...)`/`en(...)` condition suffixes are repaired by
  `guard.rs`. Runtime `<namePop:...>` only translates the display-name token
  inside the tag.
- Plugin scripts (`translate_plugins`) are off by default. `jsstr.rs` extracts
  string literals/template literals while preserving `${...}` expressions as
  keep tokens; comments/regexes/resource paths are skipped.
- Dialogue wrapping (`wrap.rs`): uses message window geometry (including custom
  windows like `inazuma/SkitMessageWindow`), font metrics (including WOFF
  decoding), escape codes and face images. `ApplyOptions.wrap_dialogue`
  controls it.
- Apply writes values back to `data/*.json`, `102` choice commands, plugin
  entries etc.; originals are backed up for Undo. Undo per file or all.

## Ren'Py (`renpy.rs`, `renpy_save.rs`)

- Detection: `game/` scripts/archives plus runtime or
  `game/script_version.txt`.
- Extracts dialogue, menus, captions, `Character(...)` names, `_()`/`_p()` UI
  strings, screen-language literals, Japanese string literals in Python data
  blocks, CSV/TSV/JSON/YAML values from loose `game/` and `.rpa`.
- Skips `tl/`, `cache/`, `saves/`, existing translation packs.
- Preserves Ren'Py text tags `{...}` and interpolations `[...]` with the guard.
- Apply does **not** rewrite original `.rpyc`/`.rpa`; it emits
  `game/tl/mima/mima.rpy` + `game/mima_language.rpy` (language pack + runtime
  `StringTranslator` wrapper). Originals are backed up for Undo.

## KiriKiri (`kirikiri.rs`, `ksd.rs`)

- Projects are registered from folders containing `.xp3` archives; loose `.ks`
  files are also handled.
- XP3 archive reading/writing preserves unrelated entries byte-for-byte.
- **Protected XP3**:
  - Detection: entry `info_flags & 0x80000000` and/or marker
    `This is a protected archive`.
  - Outer layer: zlib decompress, then XOR each byte with
    `((adler32 >> 3) & 0xff)`; stored Adler-32 is over outer plaintext.
  - Script container (`.ks`/`.tjs`) starts with `FE FE 01 FF FE`; payload words
    use involution `f(x) = (((x >> 1) ^ (x << 1)) & 0x5555) ^ (x << 1)`.
  - Re-encode mirrors both layers: wrap scripts back into container, compute
    Adler-32 over wrapped bytes, apply outer XOR, zlib compress, preserve
    flags/sizes/Adler. `.sig` files are not regenerated; existing signature
    check bypass patches remain where needed.
  - `inspect_kirikiri_encryption` / `verify_kirikiri_roundtrip` (also exposed
    through MCP) should stay read-only; round-trip tests compare all protected
    entries byte-exactly.
- KAG/TJS extraction and tag repairs live here; keep `[emb ...]`, `[pcms]`,
  etc. intact. `ksd.rs` handles KSD metadata/style editing.

## Images (`images.rs`, `image_apply.rs`, `ocr.rs`)

- `images.rs` scans engine image roots, handles RPG Maker encrypted suffixes
  (`.png_`, `.rpgmvp`, etc.) via header/key from `System.json`, decodes TLG
  (`tlg-rs`) for previews, exports decrypted/decoded images to `<game>/extract/`
  preserving relative paths.
- `ocr.rs` sends masked preview images to the active vision provider:
  - `extract_image_text_with_regions` masks hidden (`exclude`) areas, adds
    targeted passes for forced-check (`include`) areas, refines boxes with
    pixel/line detection and crop OCR, filters excluded regions.
  - `extract_image_text_in_mask` OCRs only one check-area crop for fast
    targeted translation.
  - OCR responses are JSON `{items:[{text,bbox,...}]}` normalized 0..1000.
- `image_apply.rs` renders translated text into images: transparent clear on
  text layers, background interpolation on opaque UI/art, font fitting/wrap/
  rotation, hidden masks preserved; writes back via engine rules (RPG Maker
  re-encryption, TLG6 re-encode preserving flavour, KiriKiri archive rewrite).
- Undo restores original image bytes. Never rewrite an image if its translation
  is unchanged (plain numbers/badges) or not explicitly applied.
- `Images.jsonl` stores per-image regions, styles/source edits, check/hide
  masks, cached translations. `images.rs::save_images_cache` is atomic.

## Save Editor (`savefile.rs`, `nrbf.rs`, `es3_save.rs`, `renpy_save.rs`,
`openbor_save.rs`, `save_knowledge.rs`)

- Supported: JSON/SAV, compressed RPG Maker MV/MZ saves, KiriKiri KSD,
  Ren'Py pickle/zip saves, OpenBOR highscore/config, Unity `.NET` BinaryFormatter
  (`nrbf.rs`), Easy Save 3 `.es3`/`.txt`.
- Writes preserve format/style where possible, create `<file>.bak`, and refuse
  to overwrite a file changed on disk since load. MCP save writes require
  `confirm=true`; staging tools do not touch disk.
- `save_knowledge.rs` collects deterministic field facts/context, persists user
  notes + AI guesses in `saves.jsonl`, loads bounded prompt batches, and calls
  the active provider via `ExplainOptions`. User notes are authoritative.

## Cheats and launcher (`cheats.rs`, `launcher.rs`)

- RPG Maker/Ren'Py cheat UI install/update/uninstall writes only within the game
  and keeps backups; `plugins.js` is edited carefully.
- Launcher builds Wine/Proton/umu + bwrap command lines, default/per-game
  prefixes, locale/offline toggles, snapshots/signals process trees, captures
  logs, and detects window appearance where available.
- `system_check.rs` probes launcher dependencies (including a real bwrap
  offline probe), active provider health/model, CJK fonts and config writes;
  missing Bubblewrap disables sandbox controls with a `(disabled: ...)` note
  and blocks sandboxed launches while Raw mode stays available.
- Keep backups/restores exact and don't modify games outside explicit actions.
