//! Game launcher ported from `~/Games/Prefix/env.sh`.
//!
//! Builds the same umu-run/Proton environment and bubblewrap sandbox, with
//! support for native launchers (`.sh`, `.py`, executables) as well as Windows
//! `.exe` files, per-launch locale overrides, online/offline sandboxing, NW.js
//! chromium-args patching, and a log file at `~/Games/Prefix/latest.log`.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

include!("launcher/01_bwrapoptions.rs");
include!("launcher/02_build_bwrap_args.rs");
include!("launcher/03_patch_nwjs_chromium_args.rs");
include!("launcher/04_detect_game_window.rs");

#[cfg(test)]
mod tests {
    include!("launcher/tests/01_tests.rs");
    include!("launcher/tests/02_custom_and_default_prefix_paths_are_expanded_and_bound.rs");
}
