//! KiriKiri save data (`.ksd` / `.kdt`).
//!
//! File layout:
//! - 5-byte signature: `FE FE 02 FF FE`
//! - `u64` little-endian compressed payload size
//! - `u64` little-endian uncompressed payload size
//! - zlib stream containing a UTF-16LE TJS2 value expression such as
//!   `(const) %[ "key" => 123, ... ]`.
//!
//! We decode the TJS2 subset KiriKiri writes for saves into `serde_json::Value`
//! (objects/arrays/scalars, `void` → `Null`) so the Save Editor can reuse its
//! normal tree/editing code, then serialize it back in the same layout/style.

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{Map, Number, Value};
use std::io::{Read as _, Write as _};

include!("ksd/01_ksd_header.rs");
include!("ksd/02_parser.rs");
include!("ksd/03_tests.rs");
