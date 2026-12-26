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

## TyranoScript (`tyrano.rs`)

- Detection: Electron releases with `resources/app.asar` (or `app.asar`)
  containing `data/scenario/*.ks` and `tyrano/`, or loose `data/scenario/*.ks`
  (including `resources/app/data/scenario`).
- Scenario `.ks` scripts are extracted from the ASAR (or loose files):
  dialogue lines, `text=` UI attributes (`glink`, `ptext`, `button`, ...),
  `jname=` character display names, `tb_eval val=` text, `[eval]`/`[tb_eval]`
  string literals, and CJK string literals in `[iscript]` blocks. Internal
  `name=`, `target=` labels, storage paths, regexes and JS logic are skipped.
  Engine/UI messages in `tyrano/lang.js` (`window.tyrano_lang`, including
  save-transfer and error alerts) are extracted as `#lang:` slots and replaced
  in place without rewriting the surrounding JS.
- TyranoScript/KAG tags (`[r]`, `[p]`, `[emb exp="..."]`, `[font ...]`) are
  preserved with the KAG guard and keep-tokens. Internal runs of full-width or
  repeated spaces used for UI column alignment are encoded as keep markers
  during translation and repaired on Apply/guard even for older translations.
- Speaker directives (`#【田中さん】`) are resolved through Tyrano's
  `jcharas` alias table built from `chara_new` jnames. Direct Apply rewrites
  those aliases to the stable character `name` id before/while translating so
  translating `jname` does not make the engine fall back to the raw Japanese
  speaker name; language-pack mode includes both the original jname and chara
  id in its `charas` map.
- Older TyranoScript parsers removed ASCII spaces inside quoted tag parameters
  (pre-`KeepSpaceInParameterValue`, or config value `1`). When Mima detects
  that parser, translated `text=`/`jname=`/`val=` attributes and `[eval]`
  string-literal display strings get NBSP (`U+00A0`) instead of ASCII spaces;
  dialogue lines and `[iscript]` literals keep ordinary spaces. Newer parsers
  preserving parameter spaces are left unchanged.
- Tyrano `glink`/`button` labels with a fixed `width=` shrink their `size=` so
  longer translations stay on one line instead of wrapping. Variable labels
  (`text="&f.var"`) are sized from the widest translated value assigned to
  that variable in the scenario scripts (`[eval]`/`[iscript]`).
- Fixed-coordinate TyranoBuilder fragments (`金`, `土`, `日`, `週`, `曜`,
  `あと`, `万`, `円`, `所持金`, etc.) are normalized deterministically for
  English projects (`Fri`/`Sat`/`Sun`, `week`, `day`, `left`, `10k`, `yen`,
  `Money`) so a small model cannot shift a weekday sequence into static wrong
  labels or turn the compact `万` slot into unreadably tiny `10,000`.
- Long whole-line translations are measured using `message_window.ks` margins,
  `Config.tjs` font size, and game font metrics (including fonts inside the
  ASAR). Lines that would wrap and overflow the window are wrapped in inline
  `[font size=...]` tags and restored to the default size; re-applying is
  idempotent. Fixed-coordinate `ptext`/`mtext` labels are shrunk to their
  original footprint or explicit `width=` box so translated status bars and
  date fragments do not overlap neighboring UI.
- Apply defaults to TyranoScript's built-in language-pack mode when the engine
  contains `lang_set`/`convertLang`: it writes `data/others/lang/mima.json`
  (scenes/tag/charas/systems maps) and prepends `[lang_set name="mima"]` to the
  startup scenario, preserving original Japanese scripts and allowing
  `[lang_set name="default"]` switching. Unsupported expressions (`[eval]` /
  `[iscript]`, ruby-expanded lines, tag-mismatched lines) patch only those
  lines directly; engines without `lang_set` fall back to full direct mode.
  The per-project `force_tyrano_replace` / **Forced translate** option always
  uses legacy direct script replacement (and enables dialogue auto-fit).
- Direct apply rewrites only changed `.ks`/`tyrano/lang.js` entries while
  preserving all other ASAR entries (images/audio/scripts) byte-for-byte; text
  and all translated images share one archive rewrite per Apply (no per-image
  multi-gigabyte copies). Language-pack mode adds a new ASAR entry in the same
  single rewrite. Backups + generic Undo restore the original archive (batching
  embedded image restores on full Undo); loose language-pack files are recorded
  as created so Undo removes them. Loose files are edited atomically.
- Images under `data/bgimage`, `data/fgimage`, `data/image` inside the ASAR
  are exposed as virtual paths for preview/OCR/apply.
- Manual **Replace image…** writes an edited image file into the selected
  asset (loose or embedded in XP3/RPA/ASAR) with original backup/Undo support;
  replacements are resized to the original pixel dimensions and existing RPG
  Maker encryption/format and TLG flavour are preserved.

## TyranoScript

TyranoScript games keep their KAG3-style `.ks` scenarios in
`data/scenario/`. Desktop/Electron releases bundle the whole project in
`resources/app.asar`; Mima reads and rewrites that ASAR while preserving every
untouched entry byte-for-byte, and also supports loose/web TyranoScript
folders.

Mima extracts dialogue lines, `text=` UI attributes (`glink`, `ptext`,
`button`, ...), `jname=` character display names, `tb_eval val=` strings,
`[eval]`/`[tb_eval]` string literals, and CJK string literals in `[iscript]`
blocks. Internal `name=` identifiers, `target=` labels, storage paths and JS
logic are left untouched. TyranoScript/KAG tags such as `[r]`, `[p]` and
`[emb exp="..."]` stay intact through the KAG guard. Images under
`data/bgimage`, `data/fgimage`, and `data/image` are exposed as virtual paths
inside the ASAR for preview, OCR, and Apply.

## LiveMaker 3 (`livemaker/`)

- Detection: a root VFF archive (`game.dat`, or an `.exe` with an `lv` trailer)
  whose directory contains `.lsb` scripts. Split `.dat` + `.001` parts are read
  as one logical stream.
- VFF directory filenames and 64-bit offsets use LiveMaker's XOR key stream;
  payload compression codes are 0=zlib, 1=stored, 2/3=encrypted (encrypted
  payloads are preserved untouched and skipped, never modified).
- LSB parsing understands LiveMaker 3 command layouts (`version 103..117`) and
  `TpWord` glyph bodies (`version >= 102`). Extraction covers `TextIns` text
  runs (preserving line breaks and skipping inline events/variables), `AddArray`
  choice literals, caption/button `PR_TEXT` literals, and visible `SetProp`
  property-50 caption literals. Inline `NAMELABEL` speaker labels reference
  `.gal` image files and are not text.
- Apply rebuilds only changed TpWord bodies (copying the first glyph's style,
  updating decorator counts) and replaces literal byte spans; untouched archive
  entries are copied byte-for-byte. Entire archive parts are backed up (hard
  link when possible) before the single atomic temp-file rewrite, so generic
  Undo restores all parts exactly.
- Deliberately out of scope initially: `.lpm` preview-menu XML `<Name>` labels
  (script identifiers tied to system-menu code) and `.gal` images.

## Artemis Engine (`artemis/`)

- Detection: a root PF8 archive (`pf8`/`pf6` magic, e.g. `game.pfs` and split
  continuation parts `game.pfs.000`, `.pfs.001`, ...).
- PF8 v8 payloads XOR each byte with `SHA1(directory)[i % 20]`, where the
  directory block is the count + records + trailing table; `pf6` is unencrypted.
  Apply rebuilds the directory (same names/order/trailer), computes the new
  key, streams untouched entries with `old_key[i % 20] ^ new_key[i % 20]`,
  writes modified entries encrypted with the new key, and preserves
  unreferenced gaps between entries and trailing data.
- `.ast` files are Lua table literals: dialogue under `text.[n].ja` (including
  `[[long strings]]`), choices under `text.[n].select.ja`, speaker names under
  `text.[n].name.name`. Commands, character ids (`ch=`, `act=`, `disp=`) and
  resource paths are not translated. Repeated speaker names are extracted once
  per game; Apply resolves the canonical token's current value and replaces
  all matching speaker-name tokens, so re-Apply after editing works.
- `list_windows*.tbl` extracts Japanese value strings while skipping
  `["..."]` table keys used as identifiers. `.lua` extracts Japanese display
  strings while skipping `[...]` table indices and `==`/`~=` comparison values.
  Bracketed placeholders (`[num]`, `[name]`, ...) are guard keep-tokens.
- Script edits are spliced into string literals by lexer-token ordinal, leaving
  CRLF layout and unrelated bytes intact. Archive parts are backed up as one
  manifest unit before the atomic temp-file rewrite, so generic Undo restores
  originals byte-exactly.
- PF8 image entries are exposed as virtual paths (`<archive.pfs>/image/...`)
  to the Images browser, preview/OCR, image-text Apply, and manual Replace
  image. Replacements across the same archive are batched into one PF8
  rewrite; Undo batches embedded restores and skips entries already restored
  by a whole-archive backup. Embedded fonts in PF8 archives are included in
  the image renderer's game font list. Audio entries are left untouched.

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

- RPG Maker/Ren'Py/TyranoScript cheat UI install/update/uninstall writes only
  within the game and keeps backups; `plugins.js` is edited carefully, and
  TyranoScript loads `mima_tyrano_cheats.js` from beside `index.html`/`app.asar`
  while patching `index.html` in place (same byte length via comment
  stripping/padding) with the original backed up for uninstall.
- Launcher builds Wine/Proton/umu + bwrap command lines, default/per-game
  prefixes, locale/offline toggles, snapshots/signals process trees, captures
  logs, and detects window appearance where available.
- `system_check.rs` probes launcher dependencies (including a real bwrap
  offline probe), active provider health/model, CJK fonts and config writes;
  missing Bubblewrap disables sandbox controls with a `(disabled: ...)` note
  and blocks sandboxed launches while Raw mode stays available.
- Keep backups/restores exact and don't modify games outside explicit actions.
