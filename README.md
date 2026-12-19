# Mima

**Mima** is a local game-translation suite for **RPGMaker MV/MZ**, **Ren'Py**, and **KiriKiri** games. It pairs a desktop app (`mima`) with an MCP server (`mima-mcp`) so AI clients can inspect projects and run translations too.

- **Strings** — extract dialogue and UI text, translate it with a local Ollama model using project style/glossary prompts, preserve engine control codes and tags, then apply or undo changes.
- **Images** — browse game assets, detect baked-in text with a vision model, translate and overlay it, and write changes back to loose files or archives.
- **Reversible edits** — original files and archive entries are backed up before Apply, so Undo can restore them exactly.

> **Personal project:** This is my personal project. I don't guarantee it will work for you or care if it doesn't — I'm not trying to make it work on any device other than my own. You're welcome to use it as a reference.

## Supported engines

Mima detects a project's engine from its files and runs an engine-specific
extractor and applier for strings and images:

| Engine | Detection | Where translatable content lives |
| --- | --- | --- |
| RPGMaker MV/MZ | `data/System.json` plus `js/rpg_core.js` or `js/rmmz_core.js` (or under `www/`) | `data/*.json`, `js/plugins.js`, `js/plugins/*.js` (opt-in), `bookshelf/*.txt`; images under `img/` |
| Ren'Py | `game/` scripts/archives plus the Ren'Py runtime or `game/script_version.txt` | compiled `.rpyc` scripts (loose or in `.rpa`), CSV/TSV/JSON/YAML data, loose/RPA images |
| KiriKiri | one or more `.xp3` archives at the game root | `.ks` KAG scripts and image entries inside `.xp3` archives (plus loose `.ks` files) |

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
Runtime plugin tags are the exception: `<namePop:...>` labels in event notes
and annotation commands are extracted without their numeric/color arguments,
so floating event names can be translated without breaking the tag. Spaces in
the translated label become ideographic spaces, because the plugin splits tag
arguments on ordinary spaces.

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
hardcoded Japanese string literals from `js/plugins/*.js`. It is off by default
because plugin source is code; comments, template literals, and resource paths
are skipped. Toggling the option re-extracts the string list (old translations
are merged back by key).

### Dialogue wrapping

RPG Maker does not wrap message text to the window width: Japanese source lines
usually fit, but longer English translations run off the edge. When applying
translations, Mima wraps each translated dialogue line to the real message-window
width using the game's `System.json` geometry and font metrics (MV and MZ,
including WOFF fonts). Extra message commands are inserted as needed, escape
codes such as `\C[2]` and `\FS[22]` are preserved, and a face image narrows the
text area correctly. This is on by default; turn it off in **Settings →
Translation → Auto-wrap translated dialogue** if a game handles wrapping itself.
MCP and CLI applies use the default.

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
- **KiriKiri / other engines** — no generic installable cheats yet; the Save
  Editor hop still works when a supported save file is present.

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
`--new-session` — and falls back to SIGKILL after two seconds.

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

## Projects and per-project settings

A new project is created with a name, game folder, source language, target
language, and style preset. The **Settings** page holds app-wide defaults; the
gear button next to **Translate** opens the current project's settings
(**General**, **Translation**, and **Applied files**) where source, target, and
style can be overridden. The preset **Default** follows the app default;
**Faithful**, **Natural**, and **Localized** add style guidance to the
translation prompt.

**Applied files** lists every file whose original text is currently backed up.
Each row has its own **Undo**, so a plugin or data file can be restored on its
own while the rest stay translated — useful for narrowing down which file broke
something. **Undo all** restores everything. For wrapped dialogue, the backup is
the pre-wrap file, so undo also removes any message commands inserted while
applying. Translations remain saved in Mima, so the file can be re-applied after
adjusting the text.

The project editor sidebar has a **Strings / Images** switcher above the search
field. **Strings** is the translation table. **Images** shows the engine's
discovered image assets as a collapsible file tree: RPG Maker's `img/` (or
`www/img/`), Ren'Py's loose `game/` images and `.rpa` entries, and KiriKiri
entries inside `.xp3` archives (including `.tlg`). Selecting a file previews
it in the main panel with its size, format, dimensions, and encryption state.
RPG Maker encrypted images are decrypted and KiriKiri TLG images decoded into
a temporary preview cache (the game files are not modified), and the refresh
button rescans the tree. **Extract text** uses the configured Ollama model
(which must support vision) to detect text baked into the selected image;
results appear in the right-hand **Text in image** panel and as bounding boxes
over the preview. Click a result to select
it, then drag a rectangle on the image to redraw its box (handy for decorative
badge letters). The drawing toolbar also has **✓ Check** and **✕ Hide** tools:
check areas get a targeted OCR pass so text there is always inspected, while
hidden areas are masked to flat gray before the image is sent to the AI and
their detections are dropped. Right-click a check/hide area to **Rename** or
**Delete** it. The **Translate** button in the Text in image header translates
the extracted image strings with the current model/glossary and shows each
source → translation in the sidebar. **Show AI view (blocked areas hidden)**
switches the preview to the masked image actually sent to the model; the same
masked image is also written to `<game>/.mima/tmp/prompt.png` for inspection.
OCR results, translations, check areas, and hidden areas are persisted per
image in the project cache's `Images.jsonl` next to `strings.jsonl`. Next to
**Translate** is **✓ Apply translation / ↺ Undo translation** for the selected
image: applying erases translated text boxes (transparent clear on text layers,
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
| `load_save` | Load one direct save file (not a folder) into the session: JSON/SAV, KiriKiri, RPG Maker MV, Ren'Py, OpenBOR, Unity `.NET` BinaryFormatter, or Easy Save 3 `.es3`/`.txt`. Returns format, field counts, types, top-level keys, and pending state. |
| `get_save_info` | Summary for a direct save file (loading it if needed): format, field/kind counts, top-level keys, and staged pending changes. |
| `list_save_fields` | Paginated/searchable editable save fields with exact `path`, `kind`, `value`, and normalized `template` (filter by `query` and/or `kind`). |
| `get_save_field` | One save field by exact path, including deterministic field context/examples and saved notes/explanations from `saves.jsonl`. |
| `set_save_values` | Stage value edits in memory for an existing field (does **not** write disk); returns old/new pending changes to review. |
| `write_save` | Write staged changes back to the save file in its original format, keeping `<file>.bak`. Requires `confirm: true` after the user confirms the pending changes; refuses if the file changed on disk since load. |
| `discard_save_changes` | Drop unsaved staged save edits and reload the file from disk. |

Translation jobs use the app's configured Ollama model, prompt and glossary.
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
