//! Ren'Py `.save` archive support for the Save Editor.
//!
//! A Ren'Py save is a ZIP archive containing `log` (a protocol-5 pickle of
//! `(store_roots, rollback_log)`), `json` metadata, a screenshot, and a
//! SHA-1/P-256 save signature. We expose editable store variables as a JSON
//! tree, surgically synchronize edits back into the parsed pickle graph, and
//! re-sign the rewritten `log` with Ren'Py's local token key so the game loads
//! the edited save without an unknown-token prompt.

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use base64::Engine as _;
use flate2::bufread::ZlibDecoder;
use flate2::read::DeflateDecoder;
use flate2::write::{DeflateEncoder, ZlibEncoder};
use flate2::Compression;
use num_bigint::{BigInt, BigUint};
use num_traits::{One, ToPrimitive, Zero};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

include!("renpy_save/01_renpysavemeta.rs");
include!("renpy_save/02_read_zip.rs");
include!("renpy_save/03_byte.rs");
include!("renpy_save/04_run.rs");
include!("renpy_save/05_picklewriter.rs");
include!("renpy_save/06_rvalue_to_json.rs");
include!("renpy_save/07_sync_roots.rs");
include!("renpy_save/08_jac_add_mixed.rs");
include!("renpy_save/09_tests.rs");
