//! KiriKiri support: read and rewrite `.ks` scenario scripts stored in XP3
//! archives (or loose), extract KAG dialogue/UI strings, and apply
//! translations back into the archives byte-for-byte with backup/undo.
//!
//! Only text scripts are touched. Image entries in an XP3 archive are copied
//! through unchanged; no image translation is attempted here.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

include!("kirikiri/01_xp3_magic.rs");
include!("kirikiri/02_inspect_kirikiri_encryption.rs");
include!("kirikiri/03_rebuild_xp3.rs");
include!("kirikiri/04_message_start.rs");
include!("kirikiri/05_keep_tokens.rs");
include!("kirikiri/06_eval_span.rs");
include!("kirikiri/06_extract_kirikiri.rs");
include!("kirikiri/07_replace_archive_entry_bytes.rs");
include!("kirikiri/08_tests.rs");
