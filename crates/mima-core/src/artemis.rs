//! Artemis Engine support.
//!
//! Artemis games store their assets and scripts in PF8 archives named
//! `<name>.pfs`, optionally split across independent continuation files
//! `<name>.pfs.000`, `.001`, ... Each PF8 file has its own directory and
//! payload encryption key (SHA-1 of the directory). Dialogue and choices live
//! in Lua-table `.ast` scripts; UI labels live in `list_windows*.tbl`; and
//! visible system messages live in `system/**/*.lua`.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

include!("artemis/00_sha1.rs");
include!("artemis/01_pf8.rs");
include!("artemis/02_lua.rs");
include!("artemis/03_scripts.rs");
include!("artemis/04_extract.rs");
include!("artemis/05_apply.rs");
include!("artemis/07_images.rs");
include!("artemis/06_tests.rs");
include!("artemis/08_image_tests.rs");
