//! JSONL cache of extracted strings.
//!
//! Extracting a full RPG Maker game parses hundreds of `data/*.json` files.
//! After the first extraction we write the result to a `.jsonl` file — one
//! header line, then one `GameString` per line — and reuse it on later loads
//! as long as no game data file is newer than the cache.

use crate::model::{GameString, StringTable};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

include!("cache/01_keep_tokens_for.rs");
include!("cache/02_plugin_file.rs");
include!("cache/03_fresh_tyrano.rs");
include!("cache/04_fresh_livemaker.rs");
include!("cache/05_fresh_artemis.rs");
include!("cache/06_cleanup.rs");
