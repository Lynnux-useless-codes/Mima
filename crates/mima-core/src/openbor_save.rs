//! OpenBOR save data support for the Save Editor.
//!
//! OpenBOR 4.0 build 7612 stores several fixed C structs in `Saves/`:
//! - `<pak>.sav`: one or more `s_savelevel` records (native continue data)
//! - `<pak>.hi`: `s_savescore` high-score table
//! - `<pak>.cfg`: `s_savedata` engine settings
//! - `<pak>.s00`, `.s01`, ...: generated script files with `setglobalvar`
//!   calls and `changemodelproperty` model-select flags.
//!
//! The binary formats are little-endian and use the struct layouts from the
//! exact OpenBOR commit shipped with the game (`632699c`).

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use serde_json::{Map, Number, Value};
use std::fmt;

include!("openbor_save/01_savelevel_size.rs");
include!("openbor_save/02_level_record_to_json.rs");
include!("openbor_save/03_parse_script_string.rs");
include!("openbor_save/04_sync_script.rs");
include!("openbor_save/05_tests.rs");
