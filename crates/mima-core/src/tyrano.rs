//! TyranoScript (Electron ASAR or loose `data/scenario`) engine support.
//!
//! TyranoScript stores KAG3-style `.ks` scenario scripts with JS `[iscript]`
//! blocks and `text=`/`jname=` UI attributes. Electron releases pack the whole
//! project (including `data/scenario`) into `resources/app.asar`.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::{BTreeMap, HashMap, HashSet};

include!("tyrano/01_asar.rs");
include!("tyrano/01_asar_add.rs");
include!("tyrano/02_extract.rs");
include!("tyrano/02_extract_js.rs");
include!("tyrano/02_lang.rs");
include!("tyrano/03_attr_edit.rs");
include!("tyrano/03_apply.rs");
include!("tyrano/04_images.rs");
include!("tyrano/05_layout_tags.rs");
include!("tyrano/05_layout.rs");
include!("tyrano/07_batch.rs");
include!("tyrano/08_fit.rs");
include!("tyrano/09_lang_pack_parse.rs");
include!("tyrano/09_lang_pack.rs");
include!("tyrano/12_button_fit.rs");
include!("tyrano/13_ui_fragments.rs");
include!("tyrano/09_apply_flow.rs");
include!("tyrano/10_speaker_aliases.rs");
include!("tyrano/10_speaker_alias_tests.rs");
include!("tyrano/11_legacy_spaces.rs");
include!("tyrano/11_legacy_space_tests.rs");
include!("tyrano/12_button_fit_tests.rs");
include!("tyrano/13_ui_fragment_tests.rs");
include!("tyrano/14_line_prefix_tests.rs");
include!("tyrano/04_tests.rs");
include!("tyrano/06_lang_tests.rs");
include!("tyrano/09_lang_pack_tests.rs");
