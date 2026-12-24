//! Local dependency and capability checks for Settings → System Check and
//! the Cheats launch panel. Checks only read local files / invoke `--version`
//! or tiny probes; the selected AI provider gets one health request.

use crate::launcher;
use crate::provider::ProviderConfig;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

include!("system_check/01_checkstatus.rs");
include!("system_check/02_check_image_tools.rs");
