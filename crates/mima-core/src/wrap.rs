//! Dialogue word-wrapping for RPG Maker message windows.
//!
//! RPG Maker MV/MZ do not wrap message text by window width: a line runs off
//! the edge unless the game data contains explicit line breaks. Japanese
//! source lines fit; longer translations do not. At apply time we wrap each
//! translated line to the real message-window width using the game's font
//! metrics (TTF/OTF, and WOFF via zlib) with a conservative fallback.
//!
//! Control codes (`\C[2]`, `\FS[22]`, `\I[5]`, ...) are kept intact and are
//! not counted as text; font-size codes affect following text.
//!
//! Custom message-window plugins that shrink the box are detected too: e.g.
//! `inazuma/SkitMessageWindow` bubbles use their 776px skin image, offset text
//! by `textOffsetX`, and subtract `textRightMargin`, leaving ~628px usable.

use crate::font::FontFace;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

include!("wrap/01_applyoptions.rs");
include!("wrap/02_parse_escape.rs");
include!("wrap/03_tests.rs");
