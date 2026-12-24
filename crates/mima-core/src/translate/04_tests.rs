#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_content_denials_and_refusals() {
        assert!(is_content_denial_message(
            "OpenCode 400: request blocked by content_policy"
        ));
        assert!(is_content_denial_message(
            "ProviderRequestError moderation flagged this content"
        ));
        assert!(!is_content_denial_message(
            "OpenCode rate limit: rolling limit reached"
        ));
        let free_limit = "OpenCode rate limit: Free usage limit reached. Free models work in OpenCode (https://opencode.ai); subscribe to OpenCode Go to keep going: https://opencode.ai/go?utm_source=gateway&utm_medium=refusal&utm_campaign=free-limit (retry in 1h 11m)";
        assert!(is_rate_limit_message(free_limit));
        assert!(!is_content_denial_message(free_limit));
        assert!(!is_content_denial_message(
            "Ollama is not reachable at http://127.0.0.1:11434"
        ));

        assert!(looks_like_refusal(
            "I'm sorry, but I can't translate that content."
        ));
        assert!(looks_like_refusal("I cannot assist with that request."));
        assert!(!looks_like_refusal("{\"t\":{\"0\":\"Hello\"}}"));
    }

    #[test]
    fn parse_answer_reads_plain_and_wrapped_ids() {
        let parsed = parse_answer(r#"{"t":{"0":"Hello","1":"World"}}"#).unwrap();
        assert_eq!(parsed.get("0").map(String::as_str), Some("Hello"));
        assert_eq!(parsed.get("1").map(String::as_str), Some("World"));
    }

    #[test]
    fn splits_batches_when_provider_denies_one_string() {
        use serde_json::json;
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let server = std::thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut tmp) else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let headers = String::from_utf8_lossy(&buf[..pos]);
                            for line in headers.lines() {
                                if let Some(v) =
                                    line.to_ascii_lowercase().strip_prefix("content-length:")
                                {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(end) = header_end {
                        if buf.len() >= end + content_length {
                            break;
                        }
                    }
                }
                let Some(end) = header_end else { continue };
                let body = &buf[end..(end + content_length).min(buf.len())];
                let request: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
                let items_json = request
                    .get("messages")
                    .and_then(Value::as_array)
                    .and_then(|m| m.get(1))
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or("[]");
                let items: Vec<Value> = serde_json::from_str(items_json).unwrap_or_default();
                let denied = items
                    .iter()
                    .any(|item| item.get("text").and_then(Value::as_str) == Some("BAD"));
                let (status, response) = if denied {
                    (
                        "400 Bad Request",
                        json!({"message": "blocked by content_policy"}),
                    )
                } else {
                    let mut t = serde_json::Map::new();
                    for item in &items {
                        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                        let text = item.get("text").and_then(Value::as_str).unwrap_or("");
                        t.insert(id.to_string(), Value::String(format!("OK:{text}")));
                    }
                    let content = json!({"t": t}).to_string();
                    (
                        "200 OK",
                        json!({
                            "message": {"content": content},
                            "prompt_eval_count": 12,
                            "eval_count": 4
                        }),
                    )
                };
                let body = response.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let ai = crate::provider::ProviderConfig::ollama(
            format!("http://{addr}"),
            "mock-model",
        );
        let opts = TranslateOptions {
            ai: &ai,
            source_lang: "Japanese",
            target_lang: "English",
            instruction: "",
            glossary: &[],
            engine: crate::adapter::EngineId::RpgMakerMv,
            prompt_override: None,
            think: false,
            project_id: "",
            project_name: "",
            project_path: "",
            operation: "translate",
        };
        let items: Vec<TranslateItem> = ["A", "B", "C", "BAD"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| TranslateItem {
                id: i.to_string(),
                text: text.to_string(),
                keep: Vec::new(),
                fix: Vec::new(),
            })
            .collect();
        let control = TranslateControl::new();
        let mut results = Vec::new();
        let mut denied = Vec::new();
        let mut sent = 0usize;
        translate_batch(&opts, &items, 4, &control, &mut |outcome| {
            sent += outcome.sent;
            results.extend(outcome.results);
            denied.extend(outcome.denied);
        })
        .unwrap();
        stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(addr);
        let _ = server.join();

        assert_eq!(sent, 4);
        assert_eq!(results.len(), 3);
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].source, "BAD");
        assert!(denied[0].reason.contains("content_policy"));
        assert!(results.iter().any(|r| r.text == "OK:A"));
        assert!(results.iter().any(|r| r.text == "OK:C"));
    }
}
