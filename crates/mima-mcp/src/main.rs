//! `mima-mcp`: an MCP server over Mima's on-disk state.
//!
//! It reads the same files the desktop app writes:
//!   ~/.config/Lynnux/Mima/projects.json
//!   ~/.config/Lynnux/Mima/cache/projects/<id>/strings.jsonl
//!   ~/.config/Lynnux/Mima/cache/projects/<id>/glossary.json
//!
//! Transport is MCP Streamable HTTP on `127.0.0.1:11205` (endpoint `/mcp`).
//! `--stdio` is also supported for clients that prefer to spawn the server.

use mima_mcp::rpc;
use std::io::{BufRead, Write};

const DEFAULT_PORT: u16 = 11205;

fn main() -> anyhow::Result<()> {
    let mut host = "127.0.0.1".to_string();
    let mut port = std::env::var("MIMA_MCP_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let mut stdio = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                host = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--host needs a value"))?;
            }
            "--port" => {
                port = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--port needs a value"))?
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--port must be a number"))?;
            }
            "--stdio" => stdio = true,
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            other => anyhow::bail!("unknown argument `{other}` (try --help)"),
        }
    }

    if stdio {
        return run_stdio();
    }

    let addr = format!("{host}:{port}").parse()?;
    mima_mcp::http::serve(addr)
}

fn print_help() {
    println!(
        "mima-mcp {}\n\
         \n\
         Local MCP server for Mima translation projects.\n\
         \n\
         USAGE:\n\
         \x20   mima-mcp [--host 127.0.0.1] [--port {DEFAULT_PORT}] [--stdio]\n\
         \n\
         OPTIONS:\n\
         \x20   --host <addr>   Bind address (default 127.0.0.1)\n\
         \x20   --port <port>   HTTP port (default {DEFAULT_PORT}, env MIMA_MCP_PORT)\n\
         \x20   --stdio         Speak MCP over stdin/stdout instead of HTTP\n\
         \x20   -h, --help      Show this help\n\
         \n\
         MCP endpoint: http://127.0.0.1:{DEFAULT_PORT}/mcp\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_stdio() -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let msg: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let err = rpc::parse_error(&e.to_string());
                writeln!(stdout, "{}", serde_json::to_string(&err)?)?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(response) = rpc::handle_message(&msg) {
            writeln!(stdout, "{}", serde_json::to_string(&response)?)?;
            stdout.flush()?;
        }
    }
    Ok(())
}
