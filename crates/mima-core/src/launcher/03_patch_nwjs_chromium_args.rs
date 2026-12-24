/// Patch an NW.js / RPG Maker `package.json` in place like env.sh does for
/// Chromium software-GL/media flags. Returns true when the file changed.
pub fn patch_nwjs_chromium_args(game_dir: &Path) -> Result<bool, String> {
    let package = game_dir.join("package.json");
    if !package.is_file() || !game_dir.join("nw.dll").is_file() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(&package)
        .map_err(|e| format!("cannot read {}: {e}", package.display()))?;
    let parse_text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let title = serde_json::from_str::<Value>(parse_text)
        .ok()
        .and_then(|v| {
            v.get("window")
                .and_then(|w| w.get("title"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let old_swiftshader = game_dir.join("swiftshader/libGLESv2.dll").is_file()
        && !game_dir.join("swiftshader/vk_swiftshader.dll").is_file();

    let key_pattern = "\"chromium-args\"";
    let Some(key_pos) = text.find(key_pattern) else {
        return Ok(false);
    };
    let after_key = key_pos + key_pattern.len();
    let bytes = text.as_bytes();
    let Some(colon_rel) = text[after_key..].find(':') else {
        return Ok(false);
    };
    let mut p = after_key + colon_rel + 1;
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    if p >= bytes.len() || bytes[p] != b'"' {
        return Ok(false);
    }
    let quote_start = p;
    p += 1;
    let mut escaped = false;
    while p < bytes.len() {
        let b = bytes[p];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            break;
        }
        p += 1;
    }
    if p >= bytes.len() || bytes[p] != b'"' {
        return Ok(false);
    }
    let quote_end = p;
    let old_args = &text[quote_start + 1..quote_end];
    let new_args = patch_chromium_args_string(old_args, &title, old_swiftshader);
    if new_args == old_args {
        return Ok(false);
    }
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str(&text[..=quote_start]);
    out.push_str(&new_args);
    out.push_str(&text[quote_end..]);
    std::fs::write(&package, out)
        .map_err(|e| format!("cannot write {}: {e}", package.display()))?;
    Ok(true)
}

fn patch_chromium_args_string(raw: &str, title: &str, old_swiftshader: bool) -> String {
    let leading: String = raw.chars().take_while(|c| c.is_whitespace()).collect();
    let mut tokens: Vec<String> = raw
        .split_whitespace()
        .map(str::to_string)
        .collect();
    tokens.retain(|t| t != "--in-process-gpu");

    let legend = title.contains("エロ娘LEGEND");
    if legend {
        if !tokens.iter().any(|t| t == "--in-process-gpu") {
            tokens.push("--in-process-gpu".into());
        }
    } else if old_swiftshader {
        tokens.retain(|t| t != "--use-angle=swiftshader" && t != "--use-gl=angle");
        if !tokens
            .iter()
            .any(|t| t == "--disable-accelerated-video-decode")
        {
            tokens.push("--disable-accelerated-video-decode".into());
        }
    } else {
        for flag in [
            "--use-gl=angle",
            "--use-angle=swiftshader",
            "--disable-accelerated-video-decode",
        ] {
            if !tokens.iter().any(|t| t == flag) {
                tokens.push(flag.into());
            }
        }
    }

    let needed = [
        "AudioDuckingWin",
        "GlobalMediaControls",
        "InternalMediaSession",
        "MediaSessionService",
        "SystemMediaControls",
        "WebAppSystemMediaControls",
    ];
    if let Some(idx) = tokens
        .iter()
        .position(|t| t.starts_with("--disable-features="))
    {
        let existing = &tokens[idx]["--disable-features=".len()..];
        let mut features: BTreeSet<String> = existing
            .split(',')
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect();
        let before_len = features.len();
        for f in needed {
            features.insert(f.to_string());
        }
        if features.len() != before_len {
            tokens[idx] = format!(
                "--disable-features={}",
                features.into_iter().collect::<Vec<_>>().join(",")
            );
        }
    } else {
        tokens.push(format!(
            "--disable-features={}",
            needed.join(",")
        ));
    }
    format!("{leading}{}", tokens.join(" "))
}

/// Spawn a game using the ported env.sh plan. The child starts in its own
/// process group so the UI can terminate the whole sandbox later.
pub fn spawn_game(req: &LaunchRequest) -> Result<SpawnedGame, String> {
    let home = home_dir()?;
    let prefix = resolve_launch_prefix(req, &home);
    std::fs::create_dir_all(&prefix)
        .map_err(|e| format!("cannot create Wine prefix {}: {e}", prefix.display()))?;
    let plan = build_launch_plan(req)?;
    // env.sh patches NW.js package.json after cd'ing into the game directory.
    patch_nwjs_chromium_args(&plan.cwd)?;
    if let Some(parent) = plan.log_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create log folder {}: {e}", parent.display()))?;
    }
    let log = File::create(&plan.log_file)
        .map_err(|e| format!("cannot create log file {}: {e}", plan.log_file.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|e| format!("cannot duplicate log handle: {e}"))?;

    let mut command = Command::new(&plan.program);
    command
        .args(&plan.args)
        .current_dir(&plan.cwd)
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let child = command.spawn().map_err(|e| {
        format!(
            "failed to launch `{}` from {}: {e}",
            plan.program,
            plan.cwd.display()
        )
    })?;
    let pid = child.id();
    let display_command = if plan.args.is_empty() {
        plan.program.clone()
    } else {
        format!("{} {}", plan.program, plan.args.join(" "))
    };
    Ok(SpawnedGame {
        child,
        pid,
        log_file: plan.log_file,
        command: display_command,
    })
}

/// Write a small launch note to the log file (useful before a game produces
/// its own output).
pub fn append_log_note(log_file: &Path, text: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file)
    {
        let _ = writeln!(file, "{text}");
    }
}

/// Return a file's modified time, used by tests and callers that watch logs.
pub fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A PID plus its Linux `/proc/<pid>/stat` start time, so a later signal never
/// hits an unrelated process that reused the PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackedProcess {
    pub pid: u32,
    pub start_time: u64,
}

/// Read the Linux process start time (field 22 of `/proc/<pid>/stat`).
#[cfg(target_os = "linux")]
pub fn process_start_time(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = text.rfind(')')?;
    let rest = text.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // After comm: state(3) is fields[0], so starttime(22) is fields[19].
    fields.get(19)?.parse::<u64>().ok()
}

#[cfg(not(target_os = "linux"))]
pub fn process_start_time(_pid: u32) -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn read_proc_stat(pid: u32) -> Option<(u32, u64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = text.rfind(')')?;
    let rest = text.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ppid = fields.get(1)?.parse::<u32>().ok()?;
    let start_time = fields.get(19)?.parse::<u64>().ok()?;
    Some((ppid, start_time))
}

/// Snapshot every process in the tree rooted at `root_pid`, deepest first so
/// graceful signals can reach children before their launcher exits. This walks
/// `/proc` PPid links directly, so it also finds children that called
/// `setsid()` (`--new-session`) and are no longer in the launcher's process
/// group.
#[cfg(target_os = "linux")]
pub fn process_tree(root_pid: u32) -> Vec<TrackedProcess> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let mut stats: HashMap<u32, (u32, u64)> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(text) = name.to_str() else { continue };
            let Ok(pid) = text.parse::<u32>() else { continue };
            if let Some(ppid_start) = read_proc_stat(pid) {
                stats.insert(pid, ppid_start);
            }
        }
    }
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&pid, &(ppid, _)) in &stats {
        children.entry(ppid).or_default().push(pid);
    }
    let mut order: Vec<(u32, u64)> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    queue.push_back(root_pid);
    while let Some(pid) = queue.pop_front() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(&(_, start_time)) = stats.get(&pid) {
            order.push((pid, start_time));
        }
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if !seen.contains(&kid) {
                    queue.push_back(kid);
                }
            }
        }
    }
    // Breadth-first order has ancestors before descendants; reverse it.
    order.reverse();
    order
        .into_iter()
        .map(|(pid, start_time)| TrackedProcess { pid, start_time })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn process_tree(_root_pid: u32) -> Vec<TrackedProcess> {
    Vec::new()
}

/// Send `signal` to every tracked process that is still the same process
/// (matching start time). Ignores processes that already exited.
pub fn signal_process_tree(targets: &[TrackedProcess], signal: i32) {
    #[cfg(unix)]
    for target in targets {
        if process_start_time(target.pid) == Some(target.start_time) {
            unsafe {
                libc::kill(target.pid as i32, signal);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (targets, signal);
}

