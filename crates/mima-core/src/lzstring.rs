//! Minimal LZString port compatible with `lz-string.js`'s
//! `compressToBase64` / `decompressFromBase64`.
//!
//! RPG Maker MV uses those two functions to store save data
//! (`file1.rpgsave`, `global.rpgsave`, `config.rpgsave`). The format works on
//! JavaScript UTF-16 code units, so we operate on `u16` units rather than Rust
//! `char`s (important for non-BMP characters / surrogate pairs).

use std::collections::{HashMap, HashSet};

include!("lzstring/01_key_str.rs");
include!("lzstring/02_decompress_units.rs");
