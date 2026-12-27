# Mima

**Mima** is a local game-translation suite for **RPGMaker MV/MZ**, **Ren'Py**, **KiriKiri**, **TyranoScript**, **LiveMaker 3**, and **Artemis Engine** games. It pairs a desktop app (`mima`) with an MCP server (`mima-mcp`) so AI clients can inspect projects and run translations too.

- **Strings** — extract dialogue and UI text, translate it with the active AI provider (local Ollama, OpenCode including cloud models, or Claude via the Anthropic API) using project style/glossary prompts, preserve engine control codes and tags, then apply or undo changes.
- **Images** — browse game assets, detect baked-in text with a vision model, translate and overlay it, and write changes back to loose files or archives.
- **Reversible edits** — original files and archive entries are backed up before Apply, so Undo can restore them exactly.

> **Personal project:** This is my personal project. I don't guarantee it will work for you or care if it doesn't — I'm not trying to make it work on any device other than my own. You're welcome to use it as a reference.

## Try the built-in demo

`mima --demo` opens a tiny bundled RPG Maker MV demo game with dummy Japanese
dialogue, choices, actors, items, skills, troop battle lines, plugin parameters,
a bookshelf note, and a menu image with baked-in Japanese text. It is generated
in a fresh per-run session folder under `~/.config/Mima/demo-sessions`; the game
files, project cache, translations, backups, glossary, and temporary project
entry are deleted when Mima closes, including leftover sessions from crashes or
older builds, and demo runs do not write to local Analytics. Handy for testing a
provider such as Claude without a real game or leaving anything behind.

## Releases

Pushing a version tag builds and publishes a GitHub Release automatically:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The **Release** workflow (`.github/workflows/release.yml`) tests `mima-core`,
builds `mima` and `mima-mcp` in release mode, and attaches
`mima-<tag>-linux-x86_64.tar.gz` (binaries plus README, LICENSE and
PROVIDERS.md) and `SHA256SUMS` to the GitHub Release page with generated
release notes. You can also run the workflow manually from **Actions →
Release** by entering a `v...` tag. Release binaries expect Linux desktop
runtime libraries (OpenSSL, fontconfig/freetype, X11/Wayland/XKB, Vulkan).

## Supported engines

Mima detects a project's engine from its files and runs an engine-specific
extractor and applier for strings and images:

| Engine | Detection | Where translatable content lives |
| --- | --- | --- |
| RPGMaker MV/MZ | `data/System.json` plus `js/rpg_core.js` or `js/rmmz_core.js` (or under `www/`) | `data/*.json`, `js/plugins.js`, `js/plugins/**/*.js` (opt-in), `bookshelf/*.txt`; images under `img/` |
| Ren'Py | `game/` scripts/archives plus the Ren'Py runtime or `game/script_version.txt` | compiled `.rpyc` scripts (loose or in `.rpa`), CSV/TSV/JSON/YAML data, loose/RPA images |
| KiriKiri | one or more `.xp3` archives at the game root | `.ks` KAG scripts and image entries inside `.xp3` archives (plus loose `.ks` files) |
| TyranoScript | `resources/app.asar` (or `app.asar`) containing `data/scenario/*.ks`, or loose `data/scenario/*.ks` | `.ks` scenarios (ASAR or loose), UI `text=`/`jname=` attributes, `[eval]`/`[iscript]` strings, `tyrano/lang.js` engine/UI messages; images under `data/bgimage`, `data/fgimage`, `data/image`; defaults to a `data/others/lang/mima.json` language pack when the engine supports `lang_set` |
| LiveMaker 3 | root VFF archive (`game.dat`, optional `.001` continuation parts) containing `.lsb` scripts | compiled `.lsb` LiveNovel `TpWord` dialogue, `AddArray` choices, visible caption/button/set-property text; detached `.lpm` menu XML and `.gal` images are left untouched |
| Artemis Engine | root PF8 archives (`*.pfs`, split continuation parts `*.pfs.000`, `.001`, ...) | `.ast` dialogue/choices/speaker names, `list_windows*.tbl` UI labels/help and visible `system/**/*.lua` messages; PF8/continuation PNG assets exposed to the Images tab for preview/OCR/image-text apply/manual replace, plus embedded game fonts; audio is left untouched |

Translations are always applied explicitly: each touched file or archive entry
is backed up first so **Undo** can restore it. The sections below describe how
strings and images are handled for each engine.

## RPGMaker

### Strings

For RPG Maker MV/MZ, Mima extracts dialogue and choices, actor/class/item/skill/
state/enemy/weapon/armor names and descriptions, system terms, event and map
names, and plugin parameters. A generic JSON-pointer pass then covers the rest
of `data/*.json`: unknown fields, extra command parameters (change-name,
profiles, scrolling text), choice lists, `MapInfos.json`, and custom data
files. Notes, scripts, audio names, resource filenames, and editor-only
tileset/animation/switch labels are skipped so they are never translated.
Plugin markup is protected from translation: `<NEW:キャラ:スキル名>`,
`<習得可:キャラ>`, `<♥>`, and similar `<...>` tags stay byte-for-byte intact so
plugins such as `ChoiceBadge` still recognize their actor/skill identifiers,
and MPP_ChoiceEX `if(...)` / `en(...)` condition suffixes are restored exactly
when a model drops or mangles them. Runtime `<namePop:...>` labels in event
notes and annotation commands are the exception: only the display-name token
inside the tag is extracted, and spaces in the translated label become
ideographic spaces because the plugin splits tag arguments on ordinary spaces.

Caches from an older extractor are re-extracted on open; prior translations and
original sources are merged back by key, so nothing already translated is lost.
Choices are written back to the 102 command that the game actually reads.
Plugin-command arguments are followed through nested JSON strings, so plugin
`choices` arrays are translated without changing switch or result numbers;
each `struct<choices>[]` item stays a JSON string so `JSON.parse`-based plugins
keep working. Plugin parameter fields that hold resource names (`imageName`,
`fileName`, and matching `img/`/`audio/` filenames) are never extracted or
written back, so standing portraits and splash images keep loading.

### Plugin scripts

**Project settings → Translation → Translate plugin scripts** also extracts
hardcoded Japanese string literals from `js/plugins/**/*.js`, including plugins
kept in subfolders such as `js/plugins/option/GameOptions.js`. It is off by
default because plugin source is code; comments, regexes, and resource paths
are skipped. Template literals are supported too, with `${...}` expressions
preserved as keep tokens so code inside them is never translated. Toggling the
option re-extracts the string list (old translations are merged back by key),
so command labels like `タイトルへ` / `やめる` and messages like
``習得した${this._tab.name}スキルはありません`` can be translated safely.

### Dialogue wrapping

RPG Maker does not wrap message text to the window width: Japanese source lines
usually fit, but longer English translations run off the edge. When applying
translations, Mima wraps each translated dialogue line to the real message-window
width (including custom message windows such as `inazuma/SkitMessageWindow`,
whose bubble skin images, `textOffsetX`, and `textRightMargin` leave a narrower
text area) using the game's `System.json` geometry and font metrics (MV and MZ,
including WOFF fonts). Extra message commands are inserted as needed, escape
codes such as `\C[2]` and `\FS[22]` are preserved, and a face image narrows the
text area correctly. TyranoScript already wraps by width, so Mima instead
measures whole-line translations against the game's message-window position
margins, `Config.tjs` default font size, and game font metrics (including fonts
inside `app.asar`), then shrinks only overflowing lines with inline
`[font size=...]` tags and restores the default size afterward. Fixed-coordinate
`ptext`/`mtext` labels (status bars, date/day fragments) are independently
shrunk to their original footprint or explicit `width=` box so translations do
not overlap adjacent UI. This is on by default; turn it off in **Settings →
Translation → Auto-fit translated dialogue** if a game handles wrapping itself. MCP and CLI applies use the
default.

### Images

Mima scans `img/` (or `www/img/` for MV roots) for supported image formats,
including RPG Maker's encrypted filename suffixes (`.png_`, `.jpg_`, `.jpeg_`,
`.webp_`, `.bmp_`, `.gif_`, `.rpgmvp`). Encrypted assets are detected by their
RPG Maker header, decrypted for preview and OCR with the 16-byte
`encryptionKey` from `System.json`, and left untouched on disk until Apply.
Applying writes a translated PNG and re-encrypts it with the same key for
encrypted assets. Originals are copied to the backup folder first; Undo
restores them byte-for-byte.

## Ren'Py

### Strings

Ren'Py games keep their scripts as compiled `.rpyc` files, loose under
`game/` and/or packed inside `.rpa` archives. Mima includes a small pickle
reader for the compiled script AST and skips `tl/`, `cache/`, `saves/`, and
existing translation packs. It extracts dialogue, menu choices and captions,
`Character(...)` names, `_()` / `_p()` UI strings, screen-language literals,
Japanese string literals in Python data blocks, and Japanese-bearing cells or
values from CSV, TSV, JSON, YAML, and YML data files under `game/` or inside
`.rpa` archives. Ren'Py text tags (`{...}`) and interpolation variables
(`[...]`) are kept as guard tokens so they survive translation.

### Apply: the `tl/mima` pack

Mima does not rewrite the game's original `.rpyc` scripts or `.rpa` archives
for string translation. Applying translations generates a loose Ren'Py
translation pack instead:

- `game/tl/mima/mima.rpy` — `translate mima <id>:` blocks reproduce the
  original say/menu statements (speaker, attributes, `voice` statement, etc.)
  with the translated text, and `translate mima strings:` holds `old` / `new`
  pairs for UI and other string-table text.
- `game/mima_language.rpy` — contains `define config.language = "mima"` so
  Ren'Py starts in the generated language pack. It also adds an `init 999
  python` helper that wraps Ren'Py's `StringTranslator.translate` so UI strings
  assembled at runtime (concatenated fragments, `%`-format templates, and
  mixed literal/placeholder text) are translated from the same table.

Ren'Py compiles these loose `.rpy` files itself on the next launch; Mima
removes any stale generated `.rpyc` beside them. Undo deletes generated files
(or restores backed-up originals), leaving the game's original scripts intact.

### Images

Ren'Py images are discovered as loose files under `game/` (skipping `cache/`,
`saves/`, and `tl/`) and as entries inside `.rpa` archives. Preview, OCR, and
Apply support PNG, JPEG, WebP, BMP, and GIF. Loose assets are edited in place.
For an image inside an `.rpa` archive, Apply appends the new payload and a new
index and updates the RPA-3.0/3.2 header, keeping all other entries intact;
the original entry bytes are backed up for Undo. Fonts are read from `fonts/`,
`game/fonts/`, and `.rpa` archives, falling back to installed system CJK fonts
when the game ships none.

## Cheats

The **Cheats** tab keeps a searchable history of game folders you add. Click
**Add game** in its sidebar, pick a game folder, and Mima detects the engine
and shows installable cheats for it:

- **RPG Maker MV/MZ** — the bundled **paramonos RPG Maker MV/MZ Cheat UI
  v2.3.0** (press `C` in-game: items, skills, stats, switches, variables,
  teleport, minimap, battles, game speed, message log and more; `Ctrl+K`
  searches, `M` toggles the minimap, `H` opens the message log). Installed as
  `<www>/cheat/` + `cheat-version-description.json` with a reversible
  `js/main.js` loader hook; original files are backed up first. Also an
  in-game cheat menu (F8: gold, max gold, heal party, party level +5, all
  items x99, walk-through toggle), walk-through walls, no random encounters,
  and max gold on new game. Those flags install as one
  `js/plugins/MimaCheats.js` plugin registered in `plugins.js`.
- **Ren'Py** — Python debug console + developer menu, skip unseen text, and
  unlimited rollback. Installed as `game/mima_cheats.rpy`; the bundled
  **0x52 URM Cheat Mod** archive is embedded in Mima and installed as
  `game/0x52_URM.rpa` (no external Downloads folder needed).
- **TyranoScript** — an in-game **F8 cheat panel**. Edit `f` (game), `sf`
  (system) and `tf` (temp) variables, add `+100`/`+10k` to numeric values, run
  expressions such as `f.count_money = 999999`, or jump to scenario labels.
  Search/filter matches both variable names and current values (e.g. search
  `4600` to find a variable worth 4600); the search field stays focused while
  typing. Use **Apply** to commit all edited rows at once. Works for ASAR and
  loose games; Mima writes `mima_tyrano_cheats.js` beside `index.html`/`app.asar`,
  patches `index.html` in place with a backup (no full multi-GB archive rewrite),
  and restores both on uninstall.
- **KiriKiri / LiveMaker / other engines** — no generic installable cheats
  yet; the Save Editor hop still works when a supported save file is present.

Each cheat has its own **Install / Uninstall** button; uninstalling the last
cheat removes Mima's generated plugin/script and restores backed-up originals
from the game folder's `.mima/cheats/backup` directory. Restart the game after
changing cheats. Mima looks for saves inside the game folder first (common save
folders such as `save/`, `www/save/`, `game/saves/`, `Save/`, or direct root
save files), then inside the selected game's Wine/Proton prefix
(`drive_c/users/*/AppData/LocalLow`, `Roaming`, `Local`, `Documents`,
`Saved Games`, and `ProgramData`). Prefix matching uses the game/exe/folder
names and Unity `app.info` product/company names, so games such as **V3.0.1
Steam** (`AppData/LocalLow/JoystickyLabs/Project Exhibitionist`) are found
automatically; config/log/cloud-state files are avoided in favor of save-like
files. When a save is found the game's main panel shows a `save found:` /
`prefix save:` label and **Open in Save Editor ↗** to jump straight to it (the
Save Editor sidebar then scans the save's folder). The game history sidebar supports favorites (star pins a game to
the top), engine filter chips, and search across names, paths, engines and
installable cheat names/descriptions. Hover a game row for quick
**Launch / Stop**, **Open folder** (or **Relink** when the folder is missing),
**Open log** and **Remove from history** actions. If a game folder is moved or
renamed, select it and use **Relink folder…** to keep its launch options and
cheat state. Game history and launch options are stored in
`~/.config/Mima/cheats.json`.

### Game launcher

**Settings → Games** sets the default Wine/Proton prefix path (default
`~/Games/Prefix/Mima/default`; `~` expands to your home folder). Each game's
Launch options can instead switch to its **own prefix**, shown as
`~/Games/Prefix/Mima/<game-id-or-name>`: Mima prefers a Steam app ID
(`steam_appid.txt`), DLsite code (`RJ…`/`VJ…`), or matching Mima project ID,
and otherwise sanitizes the game name. Missing prefix folders are created on
first launch. The selected game's **Launch** card has a **▶ Launch game** button that turns
into **■ Close game** while the process is running. Launching shows
**Starting…** until Mima sees the game window appear, then **Running** with the
window title (or **No window detected** if none appears within 60 seconds). An
unexpected exit is reported in the Launch card with the game's exit code and
the tail of `~/Games/Prefix/latest.log`. **▾ Launch options** exposes
an executable dropdown (`.exe`, `.sh`, `.py`, AppImage/native launchers found in
the game folder), a locale dropdown (`LANG`/`LC_ALL`: English US/UK, Japanese,
Simplified/Traditional Chinese, Korean, Spanish, French, German, Portuguese,
Russian, or system default), plus offline/online sandbox and bubblewrap/raw
toggles, and a **Bubblewrap options** group: writable home, shared host `/tmp`,
X11 socket, XDG runtime socket (Wayland/Pulse/D-Bus), `--unshare-pid`,
`--new-session`, `--die-with-parent`, `--unshare-ipc`, and `--unshare-uts`.
This is a Rust port of `~/Games/Prefix/env.sh`: `.exe` files run via
`umu-run` under the GE-Proton prefix, all launchers use bubblewrap by default,
NW.js `package.json` Chromium flags are patched when present, and output goes
to `~/Games/Prefix/latest.log`. Closing a game signals the whole process tree
Mima spawned — including children detached into their own session by
`--new-session` — and falls back to SIGKILL after two seconds. If Bubblewrap
is not installed, offline/sandbox controls are disabled and labeled
**(disabled: Bubblewrap not found)**; Raw mode remains available, and **Open
System Check** explains what is missing.

## KiriKiri

### Strings

KiriKiri games store scripts and assets in `.xp3` archives. Mima reads both
compressed and uncompressed XP3 indexes/entries. When the game ships
`xp3dec.tpm`, Mima also applies the archive's entry filter: each decompressed
entry is XORed on read with the low byte of its Adler-32, and the same XOR is
reapplied when writing back.

Mima extracts Japanese text from `.ks` KAG scripts in all root `.xp3` archives
(and loose `.ks` files), preserving each script's UTF-8, UTF-16, or Shift-JIS
encoding. Extracted strings include message lines and literal `text="..."`
attributes on tags, plus visible string literals assigned inside
`[eval exp="..."]` tags (for example character names and GUI labels).
`[ruby_c ...]` inline ruby is expanded to its base text; comments, macros,
`@`/`iscript` blocks, and Japanese inside tag attributes (other than `text=`)
are skipped. KAG control tags such as `[r]`, `[pcms]`, `[emb ...]`, and
`[ハート]` are kept as guard tokens; if a model drops or translates them,
`repair_kag_tags` restores the source `[...]` sequence because KiriKiri treats
any `[...]` as a command. Applying converts newlines in whole-line messages to
`[r]`, sanitizes quotes for tag attributes, and preserves all surrounding
script code.

### Apply

Applying text rewrites only the changed `.ks` entries (or loose `.ks` files)
with their original encoding. Modified XP3 entries are recompressed and the
archive is rebuilt with unaffected entries copied byte-for-byte; the original
archive or script is backed up first for Undo.

### Images

The Images tab lists image entries inside `.xp3` archives (`png`, `jpg/jpeg`,
`webp`, `bmp`, `gif`, `tga`, `dds`, `ico`, `svg`, and **`.tlg`**) alongside
loose assets in the regular image folders. `.tlg` is KiriKiri's native texture
format: Mima decodes TLG5/TLG6 (including `TLG0.0` `sds` wrappers) to RGBA for
preview and OCR, and re-encodes an applied TLG image as TLG6 while preserving
its TLG tags. Other edited images are written as PNG. The changed entry is
written back into its XP3 archive (reapplying the `xp3dec.tpm` XOR filter when
present), and the original entry bytes are backed up for Undo.

KiriKiri games commonly have no `fonts/` folder and rely on Windows system
fonts (this game uses MS Gothic / MS Mincho). Image text uses bundled game
fonts when present; otherwise Mima resolves installed CJK font families
through fontconfig (for example Noto Sans CJK JP / Noto Serif CJK JP) and uses
the `wght=700` axis for variable fonts so translations render bold.

## TyranoScript

TyranoScript projects keep KAG3-style `.ks` scenarios in `data/scenario/`.
Electron releases pack the project into `resources/app.asar`; Mima detects
that archive (or a loose `data/scenario/*.ks` folder) and extracts dialogue
lines, UI `text=` attributes (`glink`, `ptext`, `button`, ...), `jname=`
character display names, `tb_eval val=` strings, `[eval]`/`[tb_eval]` string
literals, CJK string literals in `[iscript]` blocks, and `tyrano/lang.js`
engine/UI messages (`window.tyrano_lang`, including save-transfer and error
alerts). Internal `name=` identifiers, labels (`target="*..."`), storage paths
and JS logic stay untouched. TyranoScript/KAG tags such as `[r]`, `[p]`,
`[emb exp="..."]` are preserved by the guard. Runs of full-width or repeated
alignment spaces used for menu columns are preserved too: new translations use
keep markers for them, and older translations get their source spacing repaired
on Apply.

By default, when the bundled TyranoScript engine has `lang_set` / `convertLang`
support, Apply builds `data/others/lang/mima.json` and prepends
`[lang_set name="mima"]` to the startup scenario, leaving the original Japanese
scenario text untouched (including character names, UI tag parameters, and
`tyrano/lang.js` `word` messages via the pack's `systems` map). Translations
the built-in language map cannot express (`[eval]`/`[iscript]` literals or
tag-mismatched lines) are still patched directly so nothing is dropped. Engine
versions without `lang_set` automatically fall back to direct replacement.

If a project needs the old direct-replacement behavior for every string
(including dialogue auto-fit `[font size]` wrappers), enable **Forced translate
(replace scripts)** in that project's Translation settings. Apply rewrites only
changed `.ks`/`tyrano/lang.js` entries (and adds the language-pack entry in the
same pass) while preserving all other ASAR entries byte-for-byte; the original
archive is backed up so Undo restores it exactly. Images under `data/bgimage`,
`data/fgimage`, and `data/image` are exposed as virtual ASAR paths for preview,
OCR, and image-text Apply.

### LiveMaker 3

A LiveMaker 3 game keeps its files in a VFF archive, usually `game.dat` with
`.001`/`.002` continuation parts split at 1 GiB. Mima reads the VFF directory
(including LiveMaker's obfuscated filenames and offsets), decompresses the
compiled `.lsb` LiveNovel scripts, and extracts dialogue text runs from
`TextIns` → `TpWord` glyph bodies, `AddArray` choice literals, and visible
caption/button/set-property strings. On Apply it patches only those script
slots (preserving inline events, styles, and unrelated archive entries) and
rewrites the archive once; the original archive parts are backed up first and
Undo restores them byte-for-byte.

Detached `.lpm` preview-menu XML `<Name>` values are script identifiers used by
the system menu and are intentionally not translated, and `.gal` (GraphicsGale)
images are not decoded/translated yet. Inline `NAMELABEL` speaker names point
to image files and stay untouched.

### Artemis Engine

Artemis games keep scripts and assets in PF8 archives named `<game>.pfs`,
optionally split into independent continuation files `<game>.pfs.000`, `.001`,
and so on. Mima reads each PF8 directory, decrypts entries with the SHA-1 of
that directory (the per-file XOR key), and extracts `.ast` dialogue, choices
and deduplicated speaker names, `system/table/list_windows*.tbl` UI labels and
help, and visible system messages in `.lua` scripts. Table keys and comparison
tokens used by game logic are left untouched.

On Apply, script edits are spliced into the original string literals while
preserving CRLF layout, unreferenced gaps, directory trailers and unrelated
archive entries. Because changing a script size changes the directory and
therefore the XOR key, Mima computes the new key and re-encrypts every entry in
the rewritten archive (streaming untouched entries with the key delta). The
original archive parts are backed up first, so Undo restores them
byte-for-byte. Keep the `.pfs` file and all `.pfs.000`/`.001` continuation
parts together; the original `.iso` is not needed once the game folder has
been extracted.

Images inside PF8 and continuation archives are exposed as virtual paths
(`<game>.pfs/image/...`, `<game>.pfs.000/image/...`) in the Images tab for
preview, OCR, image-text Apply and **↻ Replace image…**. Embedded game fonts
are also available to the image renderer. Image replacements are batched into
one rewrite per archive and Undo restores originals byte-for-byte; audio
entries are left untouched.

## Projects and per-project settings

A new project is created with a name, game folder, source language, target
language, and style preset. The **Settings** page holds app-wide defaults; the
gear button next to **Translate** opens the current project's settings
(**General**, **Translation**, and **Applied files**) where source, target, and
style can be overridden. The preset **Default** follows the app default;
**Faithful**, **Natural**, and **Localized** add style guidance to the
translation prompt.

**Settings → AI Provider** selects the one active backend used everywhere
(translation, image OCR, and save-field explanations):

Providers and how to add new ones are documented in [`PROVIDERS.md`](PROVIDERS.md).

- **Ollama** — local Ollama at the configured host/port; the model must be
  installed and, for image OCR, vision-capable.
- **OpenCode** — uses an OpenCode server. By default the local server is
  auto-discovered from `~/.local/state/opencode/service.json` (start it with
  `opencode serve`); a custom server URL and password can be entered in
  Settings. Models are listed as `provider/model`, so configured cloud/local
  providers (for example `opencode-go/*`) can be selected directly. OpenCode
  free models (`opencode/*`) are only usable inside the OpenCode CLI app and
  not through the API/server, so Mima hides and rejects them. For image OCR
  Mima uses a temporary OpenCode session with all tool permissions denied and
  deletes it afterwards.
- **Claude** — uses Anthropic's Messages API directly (`https://api.anthropic.com`
  by default; custom base URL and API key can be entered in Settings). Paste an
  API key from `console.anthropic.com`; available models load from `/v1/models`
  and can be selected like any other provider. Text translation and image OCR
  both use the selected Claude model, and exact input/output/cache token counts
  are recorded in Analytics. API keys are stored in `~/.config/Mima/settings.json`
  like the OpenCode password, so keep that file private.

For OpenCode, **Settings → AI Provider** also shows **Usage & limits**:
- **OpenCode Go** rolling, weekly and monthly allowance meters (percent used /
  remaining and reset time). Mima reads them from `/api/experimental/usage/limits`
  and, for API-key Go accounts, directly from OpenCode's Go usage gateway using
  the stored `opencode-go` credential. If a meter is exhausted, Mima refuses to
  start a new string translation run and shows the reset time.
- **Tokens used** from OpenCode's local session statistics (total and selected
  model breakdown: input/output/reasoning/cache tokens and steps). The Go
  meters include Mima's stateless translation/OCR requests as well.
- Go models (`opencode-go/*`, e.g. `opencode-go/deepseek-v4.1-flash`) are
  listed with **Go** badges and per-million-token prices. OpenCode's free
  `opencode/*` models can only be used in the OpenCode CLI app, not via the
  API/server; Mima hides them from the list and rejects an already-selected
  `opencode/*` model with a clear error. Use Go or another provider (Ollama or
  Claude) for Mima translations.

The active provider's model, status and model list are shown in Settings and
the footer dot reflects the active backend. Click any model in the list to make
it the active model for all future translation/OCR/explanation jobs; the string
context menu also has a **Translate with model** submenu for one-off model
overrides. MCP translation jobs read the same `provider` selection from
`~/.config/Mima/settings.json`.

### System Check

**Settings → System Check** validates launcher/provider/font/storage
dependencies with status rows, details, fix hints, and **Run checks**:

- **Cheats & Launcher** — Bubblewrap path/version and an actual offline sandbox
  probe, `umu-run`, Proton runtime, `sh`, `python3`, and `hyprctl` window
  detection.
- **AI Provider** — active provider health and selected model.
- **Images & Fonts** — system Japanese/CJK font and `fc-match`.
- **Storage** — config-folder writability.

Missing optional tools only disable the features that need them; for example
Cheats disables sandbox/offline controls when Bubblewrap is unavailable while
keeping Raw mode usable.

### Analytics (local-only)

The **Analytics** tab shows usage history stored entirely on this computer in
`~/.config/Mima/analytics.jsonl`; nothing is uploaded. Recording is on by
default and can be disabled (or cleared) in **Settings → Storage → Local-only
analytics**. Existing history remains readable when recording is disabled.

Analytics includes:
- **Strings translated**, **images translated** and **tokens used** (input and
  output are shown in different colors and can be filtered to Both/Input/Output).
- **Time views**: hourly (last 24h), daily (last 30 days), weekly (last 12
  weeks), monthly (last 12 months), yearly (all years) and all-time totals.
- **Charts**: translation activity bar chart (strings + images) and token
  usage chart (stacked input/output), plus an active-period details table that
  hides empty periods.
- **Project filter**: choose All projects or a specific project; project rows
  show last activity, strings, images and input/output tokens and are clickable.
- **Models & providers** breakdown with per-model strings, images, tokens,
  events and last activity, plus an operation breakdown (strings, image text,
  image OCR, image apply, save explanations).

String batches (UI and MCP jobs), image-text translations, OCR requests, image
applies and save-field explanations record local events. Ollama, OpenCode
session calls and Claude token counts are exact; OpenCode stateless
`generate/text` requests do not return usage, so those token counts are clearly
marked as estimates.

If a provider/model refuses a batch because of one adult or policy-sensitive
string, Mima splits the batch recursively so the allowed strings still get
translated; only the refused item(s) are flagged as `provider denied` and a
toast shows the denied source preview. Selecting a model without vision for
image OCR/text translation shows a "Current model doesn't have vision" toast.

**Applied files** lists every file whose original text is currently backed up.
Each row has its own **Undo**, so a plugin or data file can be restored on its
own while the rest stay translated — useful for narrowing down which file broke
something. **Undo all** restores everything. For wrapped dialogue, the backup is
the pre-wrap file, so undo also removes any message commands inserted while
applying. Translations remain saved in Mima, so the file can be re-applied after
adjusting the text.

The project editor sidebar has a **Strings / Images / Text files** switcher
above the search field. **Strings** is the translation table. **Text files**
lists loose `.txt`/`.md` documents in the game folder (for example
`説明書き.txt`) and translates each one as a **whole document** rather than as
separate strings: **⚡ Translate file** sends the complete file with rules to
preserve line breaks, indentation, decorative bullets and spacing, shows the
translation next to the source, and **✓ Apply file** writes it back using the
original encoding and CRLF/LF style (UTF-8/UTF-16/Shift_JIS all supported).
The original is backed up for **↺ Undo**. **Images** shows the engine's
discovered image assets as a collapsible file tree: RPG Maker's `img/` (or
`www/img/`), Ren'Py's loose `game/` images and `.rpa` entries, KiriKiri
entries inside `.xp3` archives (including `.tlg`), and TyranoScript image
entries inside `app.asar` (or loose `data/bgimage`, `data/fgimage`,
`data/image`). Selecting a file previews
it in the main panel with its size, format, dimensions, and encryption state.
RPG Maker encrypted images are decrypted and KiriKiri TLG images decoded into
a temporary preview cache (the game files are not modified), and the refresh
button rescans the tree. **⬇ Export** next to **Extract text** writes the
selected decrypted/decoded image as a normal PNG/JPEG/etc. to
`<game root>/extract/` (for MV projects rooted at `www`, the folder that holds
the executable), preserving its relative path (for example
`img/pictures/foo.png_` → `<game>/extract/img/pictures/foo.png`). **↻ Replace image…**
lets you choose an edited/translated PNG/JPEG/WebP/BMP/GIF from disk and write it
into the selected asset (loose file or inside an XP3/RPA/ASAR archive), preserving
RPG Maker encryption/TLG format where applicable; the replacement is scaled to the
original asset's pixel dimensions when it differs, and the original is backed up so
**Undo** restores it byte-for-byte. The file picker starts in the matching
`extract/` folder when it exists. **Extract text** uses the active AI provider's configured vision model to detect text baked into the selected image;
results appear in the right-hand **Text in image** panel and as bounding boxes
over the preview. Click a result to select
it, then drag a rectangle on the image to redraw its box (handy for decorative
badge letters). The drawing toolbar also has **✓ Check** and **✕ Hide** tools:
check areas get a targeted OCR pass so text there is always inspected, while
hidden areas are masked to flat gray before the image is sent to the AI and
their detections are dropped. Right-click a check area for **⚡ Translate checked area** (sends only that cropped area to the vision model for OCR, then translates the detected text) plus **Rename** or **Delete**; right-click a hidden area to **Rename** or **Delete** it. The **Translate** button in the Text in image header translates
the extracted image strings with the current model/glossary and shows each
source → translation in the sidebar. Image text uses its own editable prompt
(`prompts/image_text.txt`) where brackets and punctuation are ordinary display
text rather than KAG/TJS/Ren'Py script markup, so labels such as
`[プログラム・スクリプト]` are translated normally. **Show AI view (blocked areas hidden)**
switches the preview to the masked image actually sent to the model; the same
masked image is also written to `<game>/.mima/tmp/prompt.png` for inspection.
OCR results, translations, check areas, and hidden areas are persisted per
image in the project cache's `Images.jsonl` next to `strings.jsonl`. The
Images panel header has **↶ Undo / ↷ Redo** buttons for local image edits
(check/hide areas, box resizing, manual text/style edits, hiding/removing
items, OCR updates); cached translation results are preserved rather than
undone. Next to **Translate** is **✓ Apply translation / ↺ Undo translation** for the selected
image. The **Style** button on each extracted text region opens its style
editor for font, fill/outline colors, rotation, **Text size (px)** (blank =
auto-fit, or a 4–200 px cap), and a **Word wrap** checkbox: when enabled,
Apply wraps long translations across multiple lines to fit the text box and
prefers shrinking slightly so whole English words stay intact (it only splits
a word when no fitting size works; CJK text wraps between characters). Right-click a row in the **Text in image** list for
**♻ Retranslate string**, **✎ Edit text manually…** to correct the detected source text and/or the
translation, or **Hide text**. Applying erases translated text boxes (transparent clear on text layers,
horizontal background-color interpolation on opaque UI/art), renders the
translation with the game's bold font using shrink-to-fit, preserves hidden
areas, backs up the original image, and re-encrypts, re-encodes as TLG6, or
rewrites the containing archive when needed. Undo (per image, **Undo
translations**, or **Project settings → Applied files**) restores the original
image bytes. Images with unchanged translations (e.g. numbers or badge letters)
are left untouched. The strings table context menu adds **Re-translate** for a
selected string or range.

MCP uses the same project overrides. `get_project` reports the effective values
and raw overrides under `project_translation`.

## MCP server

`mima-mcp` exposes Mima's projects to AI clients over the
[Model Context Protocol](https://modelcontextprotocol.io). It reads the same
files the desktop app writes, can create projects, and can start translations.

The desktop app hosts the server automatically in a background thread and
shows the endpoint (plus copy-ready configs for OpenCode, Claude Code,
Antigravity, and ChatGPT/Codex) in **Settings → MCP Server**. The port is
editable there and persisted as `mcp_port` in
`~/.config/Mima/settings.json` (default `11205`). The standalone
binary uses `--port` or `MIMA_MCP_PORT` instead. AI clients can also load,
inspect, and stage edits for Save Editor files (direct file paths only; folders
are rejected) and write them back after confirmation, with the usual `.bak`
backup.

Per-project cache storage can be switched in **Settings → Storage → Cache
location**:

- **App config** — `~/.config/Mima/cache/projects/<id>` (default)
- **Project folder** — `<game root>/.mima`

Existing caches are copied lazily to the selected location when a project is
opened or saved. The MCP server follows the same `cache_location` setting.

```sh
# Build (inside the dev shell so OpenSSL is available):
nix develop --command cargo build -p mima-mcp

# Serve MCP over HTTP on 127.0.0.1:11205:
./target/debug/mima-mcp

# Or: choose a port, bind address, or use stdio instead:
./target/debug/mima-mcp --port 11205 --host 127.0.0.1
./target/debug/mima-mcp --stdio
```

MCP endpoint: `http://127.0.0.1:11205/mcp` (health check: `/health`).

### Tools

| Tool | What it does |
| --- | --- |
| `list_projects` | Every known project with id, name, engine, path, and counts. |
| `create_project` | Register a game folder as a project and extract its strings (`path`, plus optional name/languages/style/`translate_plugins`/`extract`). Calling it again updates that project in place. |
| `get_project` | Full stats: translated/untranslated, origin breakdown, problems, glossary, and per-file summary. |
| `list_files` | Paginated per-file stats, sortable by name, size, or untranslated count. |
| `get_file` | Strings in one file (with 1-based `line`, source, translation, origin, problems), filtering and pagination. |
| `search_strings` | Case-insensitive search over sources and/or translations. |
| `get_glossary` | The project's fixed source → target terms. |
| `translate_project` | Start a background whole-project translation (`only_untranslated` by default). |
| `translate_files` | Start a background translation of one or more files. |
| `translate_strings` | Translate selected lines/ranges or exact keys in one file, e.g. `lines: ["5-9", "12"]`. |
| `translation_status` | Poll the current/last job: status, counts, failures, current file, elapsed time. |
| `translation_cancel` | Stop after the in-flight batch; completed strings stay saved. |
| `get_encryption_info` | Inspect a project/game path for KiriKiri Protected XP3 or RPG Maker asset encryption: type, per-archive protected counts/cipher mode, and read/write support. `list_projects`/`get_project` also include a compact `encryption_info` summary. |
| `verify_encryption_roundtrip` | Read-only KiriKiri Protected XP3 verification: decrypt and re-encrypt every protected entry in memory, checking payload, ciphertext, Adler-32 and zlib round-trip without touching disk (optional `archive`). |
| `load_save` | Load one direct save file (not a folder) into the session: JSON/SAV, KiriKiri, RPG Maker MV, Ren'Py, OpenBOR, Unity `.NET` BinaryFormatter, Easy Save 3 `.es3`/`.txt`, or Unreal EasyMultiSave `.sav` slots. Returns format, field counts, types, top-level keys, and pending state. |
| `get_save_info` | Summary for a direct save file (loading it if needed): format, field/kind counts, top-level keys, and staged pending changes. |
| `list_save_fields` | Paginated/searchable editable save fields with exact `path`, `kind`, `value`, and normalized `template` (filter by `query` and/or `kind`). |
| `get_save_field` | One save field by exact path, including deterministic field context/examples and saved notes/explanations from `saves.jsonl`. |
| `set_save_values` | Stage value edits in memory for an existing field (does **not** write disk); returns old/new pending changes to review. |
| `write_save` | Write staged changes back to the save file in its original format, keeping `<file>.bak`. Requires `confirm: true` after the user confirms the pending changes; refuses if the file changed on disk since load. |
| `discard_save_changes` | Drop unsaved staged save edits and reload the file from disk. |

Translation jobs use the app's configured AI provider (Ollama, OpenCode or
Claude), model, prompt and glossary.
Only one job runs at a time (the app and MCP share a project lock), progress is
saved after every batch, and the desktop app reloads the project when the job
finishes. When an MCP job runs for the open project, the editor header shows
live `MCP: done/total · file` progress with a **Cancel** button (for the
embedded server); jobs from a separate `mima-mcp` process show an indeterminate
“MCP translation running…” badge. Keep Mima (or the `mima-mcp` process) running
until the job completes.
Read tools never modify a project; `create_project` updates `projects.json` and
the project cache, and translation tools update `strings.jsonl`. Save tools only
accept direct save file paths (folders are rejected and never scanned);
`set_save_values` stages edits in memory, and only `write_save` with
`confirm: true` modifies a save file on disk (always keeping a `.bak` backup).
Extraction started by `create_project` runs in the background; poll
`list_projects` or `get_project` until its `extracting` flag is false before
translating.

Projects are identified by id, exact name/path, or a unique substring;
`project` may be omitted when Mima knows exactly one project.

### OpenCode

Add the server from the CLI:

```sh
opencode mcp add Mima --url http://127.0.0.1:11205/mcp
```

Or add it manually. On current V1-style configs:

```jsonc title="opencode.jsonc"
{
  "mcp": {
    "mima": {
      "type": "remote",
      "url": "http://127.0.0.1:11205/mcp",
      "enabled": true
    }
  }
}
```

On newer configs that nest servers under `mcp.servers`, use the same object
there and turn off OAuth; the `legacy` protocol setting skips the 2026-07-28
probe because this server implements the stable MCP revisions:

```jsonc title="opencode.jsonc"
{
  "mcp": {
    "servers": {
      "mima": {
        "type": "remote",
        "url": "http://127.0.0.1:11205/mcp",
        "oauth": false,
        "protocol": "legacy"
      }
    }
  }
}
```

The manual entry matters: it turns off OAuth and the 2026-07-28 probe for this
local server. If you prefer OpenCode to launch the server itself, use the stdio
transport instead (absolute path):

```jsonc
{
  "mcp": {
    "servers": {
      "mima": {
        "type": "local",
        "command": ["/absolute/path/to/mima/target/debug/mima-mcp", "--stdio"]
      }
    }
  }
}
```

A project needs to have been opened in Mima at least once so its
`strings.jsonl` cache exists. Missing caches are reported by the tool rather
than triggering an extraction.

## FAQ

### Why "Mima"?

> *"Mima — local game translation, possessed."*

The name is a **Touhou Project** reference. **Mima (魅魔)** is a vengeful spirit (*Highly Responsive to Prayers*, *Story of Eastern Wonderland*) known for possessing people.

That's the core metaphor behind the tool: Mima "possesses" a game — slipping into its data files, speaking for its characters, and putting the text back in another language.

Beyond the theme, it stuck for practical reasons:

- **Ergonomic:** Short and easy to type as the `mima` binary and clean in config paths (`~/.config/Mima`).
- **On-brand:** Memorable for a niche tool built for the same crowd that plays RPG Maker and Touhou fan games, rather than a generic name like `GameTranslator`.
