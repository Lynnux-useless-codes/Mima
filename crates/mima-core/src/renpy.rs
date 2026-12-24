//! Ren'Py engine support: detect RPA archives / compiled `.rpyc` scripts,
//! extract dialogue and string-translation entries, and apply translations by
//! generating a loose `game/tl/mima/` translation pack.
//!
//! Ren'Py `.rpyc` files are zlib-compressed pickle streams containing an AST.
//! We include a small pickle reader here so Mima does not need a Python
//! runtime just to parse a game's scripts.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::Write;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

include!("renpy/01_translation_language.rs");
include!("renpy/02_replace_archive_entry_bytes.rs");
include!("renpy/03_pickleparser.rs");
include!("renpy/04_pkey_eq.rs");
include!("renpy/05_visit_ast.rs");
include!("renpy/06_parse_python_string.rs");
include!("renpy/07_extract_renpy.rs");
include!("renpy/08_language_helper.rs");
include!("renpy/09_apply_renpy.rs");
