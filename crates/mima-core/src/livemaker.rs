//! LiveMaker 3 (LiveNovel) engine support.
//!
//! LiveMaker games ship their scripts and assets in a VFF archive (`game.dat`
//! plus 1 GiB continuation parts `.001`, `.002`, ...). Dialogue and UI text
//! live in compiled `.lsb` LiveNovel scripts. LSB `TextIns` commands carry a
//! `TpWord` body of styled glyphs; choices and captions are CP932 string
//! literals inside script expressions.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

include!("livemaker/01_vff.rs");
include!("livemaker/01_vff_write.rs");
include!("livemaker/02_lsb.rs");
include!("livemaker/02_lsb_command.rs");
include!("livemaker/03_tpword.rs");
include!("livemaker/03_tpword_text.rs");
include!("livemaker/03_tpword_write.rs");
include!("livemaker/04_extract.rs");
include!("livemaker/05_apply.rs");
include!("livemaker/06_tests.rs");
