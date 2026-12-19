# Games & Cheats — Ideas

Fresh brainstorm for the Cheats tab, game launcher, prefixes and cheat management.
(Save Editor ideas are done and removed.)

## 1. High-impact launcher reliability

### A. Launch diagnostics panel

When a game is selected, add a **Diagnostics** drawer next to Launch options:

- Resolved executable, working directory, prefix/proton path, locale, offline/online mode
- Whether display (`DISPLAY`/`WAYLAND_DISPLAY`), X11 socket, runtime dir, PulseAudio socket and system audio libs are visible
- Exact generated bubblewrap + `umu-run` command (copy button)
- Log tail (`latest.log`) with a copy/open button and highlighted common failures:
  - `cannot open shared object file` (missing runtime lib)
  - `Audio and video init failed` / NAS / PulseAudio errors
  - `mkdirat: No such file or directory` (stale temp dirs)
  - Wine prefix errors / missing executable
- Last exit code and uptime

Turns “it launches but something is wrong” into a quick concrete clue.

### B. “Did a window appear?” state — **implemented**

- `Starting…` → `Running` window detection via Hyprland; `No window detected` after 60s.
- Early/non-zero exits show exit code + log tail in the Launch card.
- **Close game** snapshots and signals the entire descendant tree (including `--new-session` children) with SIGKILL fallback.

### C. Launch presets

Per-game sandbox/mode presets with clear names:

- **Default / isolated / compatibility / raw**
- Reset to defaults button
- Show a short human summary: “Offline · isolated PID/IPC/UTS · shared X11 + runtime”
- Optional per-game preset override of the global default.

## 2. Stronger cheat management

### D. “Install recommended set” and grouped cheats

For RPG Maker and Ren'Py:

- Group built-ins (`Bundled cheat UI`, `Mima basics`, `URM archive`) with badges
- **Install recommended** / **Uninstall all** actions
- Verify / repair generated files (detect edited or missing `MimaCheats.js`, `cheat/` files, `plugins.js` entry)
- Show bundled version (e.g. Cheat UI v2.3.0) and last installed date
- Warn for old NW.js versions or packed games where cheats can't be installed.

### E. Cheat backups browser

A small list under installed cheats:

- Show what original files were backed up (main.js, plugins.js, cheat folder)
- “Restore original files” or “Remove Mima backup” after uninstall
- Open backup folder in file manager

### F. Cheat shortcuts and notes

- Show keybinds on the cheat card (`C`, `Ctrl+K`, `M`, `H`, `F8`) as small key chips.
- Quick actions: install + launch game, open game folder, open cheat config/log folder.
- Per-game cheat notes (“works in chapter 2+”, “use with Online off”).

## 3. Prefix, Proton and runtime management

### G. Prefix manager

In Settings → Games and per game:

- List known Mima prefixes with size, last used, Proton version
- **Move to own prefix / migrate prefix** action
- Open prefix folder, reset/delete unused prefix (with confirmation)
- Show whether a prefix is initialized and whether it exists yet.

### H. Proton & GAMEID selection

- Detect installed Proton versions under `compatibilitytools.d` and let the user pick one globally or per game (default GE-Proton11-1).
- Derive a better `GAMEID` per game:
  - Steam app ID from `steam_appid.txt`
  - UMU/protonfixes ID if known
  - fallback `umu-unity-shared`
- Optional per-game environment variables and arguments fields.

### I. Sandbox preview

- Expandable “Show sandbox command” with copy button.
- Preset buttons for common cases:
  - “X11 + runtime on” (default)
  - “Pure Wayland + audio” (X11 off)
  - “Full compat” (writable home + shared /tmp)
- Optional “Test display/audio” check before launching.

## 4. Game library and workflow polish

### J. Better game history UX — **implemented**

- Hover actions: Launch / Stop, Open folder (Relink when missing), Open log, Remove from history.
- Favorites (star) pin games to the top; recent order preserved inside groups.
- Engine filter chips: All / RPG Maker / Ren'Py / KiriKiri / Other.
- Search matches name, path, engine and installable cheats.
- Missing folders can be relinked while preserving launch options/cheat state.

### K. Engine and game metadata

- Read title/version from `package.json` / `renpy` metadata instead of only folder name.
- Show engine icon plus detected details (NW.js version, Ren'Py version, packed/unpacked, main.js present).
- Warn when engine is unsupported or when a Cheat UI / save format needs an unpacked game.

### L. Open-in and logs

- Buttons to open game folder, save folder, latest log, prefix folder.
- Keep the last N launch logs per game (`latest.log` + previous), or archive per game under `.mima/logs/`.
- Copy diagnostics to clipboard for bug reports.

### M. Settings backup / import

- Export/import cheats + launch options + game history (`cheats.json` + settings) for moving to another machine.
- Optional automatic backup before changing launch options.

## Suggested order

1. **Launch diagnostics + log tail** — immediate debugging value.
2. **Cheat UI grouping/repair + key chips** — makes the new bundled cheats nicer to use.
3. **Prefix manager + Proton/GAMEID picker** — deeper launcher control.
