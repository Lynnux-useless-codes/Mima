//! .NET BinaryFormatter (NRBF) save editing for the Save Editor.
//!
//! Unity/Mono games such as GachaCummy store saves with
//! `System.Runtime.Serialization.Formatters.Binary.BinaryFormatter`.
//! This module parses the wire format into a typed object graph, exposes
//! scalar/enum/collection contents as JSON for editing, and writes a compatible
//! BinaryFormatter stream back.

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use serde_json::{Map, Number, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::rc::Rc;

include!("nrbf/01_nrbfsavemeta.rs");
include!("nrbf/02_parser.rs");
include!("nrbf/03_parse_nrbf.rs");
include!("nrbf/04_writer.rs");
include!("nrbf/05_encode_nrbf.rs");
include!("nrbf/06_sync_value.rs");
include!("nrbf/07_tests.rs");
