//! Tiny dependency-free HTTP/1.1 server for the MCP Streamable HTTP transport.
//!
//! Handles POST requests at `/mcp` (and `/`), CORS preflight, a small status
//! page on GET `/`, and `GET /health`. Each connection is handled on its own
//! thread; reads are bounded so a misbehaving client cannot exhaust memory.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::rpc;

const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_HEADER_LINE: u64 = 16 * 1024;

const CORS: &str = "Access-Control-Allow-Origin: *\r\n\
                    Access-Control-Allow-Methods: POST, GET, OPTIONS\r\n\
                    Access-Control-Allow-Headers: Content-Type, Accept, Authorization, \
                    Mcp-Session-Id, MCP-Protocol-Version, Last-Event-ID\r\n\
                    Access-Control-Expose-Headers: Mcp-Session-Id, MCP-Protocol-Version\r\n";

pub fn serve(addr: SocketAddr) -> anyhow::Result<()> {
    let handle = spawn(addr)?;
    handle.join();
    Ok(())
}

/// A running server that can be stopped and dropped.
pub struct ServerHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Ask the accept loop to exit and wait for its thread.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn join(mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Bind and serve on a background thread. Returns an error if the port is
/// already in use, so the UI can show it rather than silently failing.
pub fn spawn(addr: SocketAddr) -> anyhow::Result<ServerHandle> {
    let listener = TcpListener::bind(addr)?;
    let addr = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let thread = thread::Builder::new()
        .name("mima-mcp".into())
        .spawn(move || {
            if let Err(e) = run(listener, addr, stop_thread) {
                eprintln!("[mima-mcp] server stopped: {e}");
            }
        })?;
    Ok(ServerHandle {
        addr,
        stop,
        thread: Some(thread),
    })
}

fn run(listener: TcpListener, addr: SocketAddr, stop: Arc<AtomicBool>) -> anyhow::Result<()> {
    eprintln!("[mima-mcp] listening on http://{addr}/mcp");
    eprintln!("[mima-mcp] local-only; Ctrl+C to stop");

    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                thread::spawn(move || {
                    if let Err(e) = handle_connection(stream) {
                        eprintln!("[mima-mcp] connection error: {e}");
                    }
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                eprintln!("[mima-mcp] accept error: {e}");
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    eprintln!("[mima-mcp] stopped");
    Ok(())
}

fn handle_connection(stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;

    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let path = target.split('?').next().unwrap_or("/").to_string();

    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n as u64 > MAX_HEADER_LINE {
            return respond_json(
                &mut writer,
                "431 Request Header Fields Too Large",
                &serde_json::json!({"error": "header line too long"}),
            );
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    match (method.as_str(), path.as_str()) {
        ("OPTIONS", _) => respond(
            &mut writer,
            "204 No Content",
            "text/plain; charset=utf-8",
            &[],
            true,
        ),
        ("GET", "/") => {
            let info = serde_json::json!({
                "name": "mima-mcp",
                "version": env!("CARGO_PKG_VERSION"),
                "description": "Local MCP server for Mima translation projects and save files",
                "transport": "streamable-http",
                "endpoint": "/mcp",
                "health": "/health",
                "tools": [
                    "list_projects", "create_project", "get_project", "list_files",
                    "get_file", "search_strings", "get_glossary",
                    "translate_project", "translate_files", "translate_strings",
                    "translation_status", "translation_cancel",
                    "get_encryption_info", "verify_encryption_roundtrip",
                    "load_save", "get_save_info", "list_save_fields",
                    "get_save_field", "set_save_values", "write_save",
                    "discard_save_changes"
                ],
            });
            respond_json(&mut writer, "200 OK", &info)
        }
        ("GET", "/health") => {
            respond_json(&mut writer, "200 OK", &serde_json::json!({"status": "ok"}))
        }
        ("GET", "/mcp") => {
            // We do not push server-initiated messages, so declining the SSE
            // stream with 405 is the spec-compliant choice.
            respond(
                &mut writer,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"GET /mcp is not supported (this server sends no unsolicited messages); POST JSON-RPC to /mcp.\n",
                false,
            )
        }
        ("POST", "/mcp") | ("POST", "/") => {
            let body = match read_body(&mut reader, &headers) {
                Ok(body) => body,
                Err(e) => {
                    return respond_json(
                        &mut writer,
                        "400 Bad Request",
                        &serde_json::json!({"error": format!("cannot read request body: {e}")}),
                    );
                }
            };

            let text = match String::from_utf8(body) {
                Ok(text) => text,
                Err(_) => {
                    return respond_json(
                        &mut writer,
                        "400 Bad Request",
                        &rpc::parse_error("body is not valid UTF-8"),
                    );
                }
            };

            let message: serde_json::Value = match serde_json::from_str(&text) {
                Ok(value) => value,
                Err(e) => {
                    return respond_json(
                        &mut writer,
                        "400 Bad Request",
                        &rpc::parse_error(&e.to_string()),
                    );
                }
            };

            match rpc::handle_message(&message) {
                Some(response) => respond_json(&mut writer, "200 OK", &response),
                None => respond(
                    &mut writer,
                    "202 Accepted",
                    "text/plain; charset=utf-8",
                    &[],
                    false,
                ),
            }
        }
        _ => respond(
            &mut writer,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Mima MCP server: POST JSON-RPC to /mcp\n",
            false,
        ),
    }
}

fn read_body<R: BufRead>(reader: &mut R, headers: &HashMap<String, String>) -> io::Result<Vec<u8>> {
    let chunked = headers
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    if chunked {
        return read_chunked(reader);
    }

    let len = headers
        .get("content-length")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "request body exceeds 8 MiB",
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn read_chunked<R: BufRead>(reader: &mut R) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated chunk header",
            ));
        }
        let size_text = line.trim().split(';').next().unwrap_or("");
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid chunk size"))?;
        if size == 0 {
            // Consume optional trailers.
            loop {
                let mut trailer = String::new();
                if reader.read_line(&mut trailer)? == 0 || trailer.trim().is_empty() {
                    break;
                }
            }
            break;
        }
        if body.len().saturating_add(size) > MAX_BODY {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request body exceeds 8 MiB",
            ));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
    Ok(body)
}

fn respond_json(writer: &mut TcpStream, status: &str, value: &serde_json::Value) -> io::Result<()> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    respond(
        writer,
        status,
        "application/json; charset=utf-8",
        &body,
        false,
    )
}

fn respond(
    writer: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    no_content: bool,
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         X-Content-Type-Options: nosniff\r\n\
         {CORS}",
        body.len()
    );
    if status.starts_with("405") {
        head.push_str("Allow: POST, OPTIONS\r\n");
    }
    head.push_str("\r\n");

    writer.write_all(head.as_bytes())?;
    if !no_content {
        writer.write_all(body)?;
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn server_responds_and_releases_port_on_stop() {
        let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let mut handle = spawn(addr).unwrap();
        let actual = handle.addr();

        let mut stream = TcpStream::connect_timeout(&actual, Duration::from_secs(2)).unwrap();
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("\"status\":\"ok\""), "{response}");

        handle.stop();
        let listener = TcpListener::bind(actual).expect("stop must release the port");
        drop(listener);
    }
}
