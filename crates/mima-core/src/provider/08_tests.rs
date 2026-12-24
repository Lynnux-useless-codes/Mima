#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vision_from_capabilities() {
        let show = json!({
            "capabilities": ["completion", "vision", "tools"]
        });
        assert!(show_supports_vision(&show));
    }

    #[test]
    fn rejects_text_only_capabilities() {
        let show = json!({
            "capabilities": ["completion", "tools"],
            "model_info": {"clip.has_vision_encoder": false}
        });
        assert!(!show_supports_vision(&show));
    }

    #[test]
    fn falls_back_to_projector_for_older_ollama() {
        let show = json!({
            "projector_info": {"architecture": "clip"}
        });
        assert!(show_supports_vision(&show));

        let show = json!({
            "model_info": {"clip.has_vision_encoder": true}
        });
        assert!(show_supports_vision(&show));

        let show = json!({"model_info": {"general.architecture": "llama"}});
        assert!(!show_supports_vision(&show));
    }

    #[test]
    fn parses_provider_and_model_ref() {
        let (provider, model) =
            OpenCodeBackend::parse_model_ref("opencode-go/deepseek-v4.1-flash").unwrap();
        assert_eq!(provider, "opencode-go");
        assert_eq!(model, "deepseek-v4.1-flash");

        assert!(OpenCodeBackend::parse_model_ref("deepseek-v4.1-flash").is_err());
        let cli_only = OpenCodeBackend::parse_model_ref("opencode/muse-ember-1.1-free")
            .unwrap_err()
            .to_string();
        assert!(cli_only.contains("CLI"), "{cli_only}");
    }

    #[test]
    fn handler_picks_active_backend() {
        let ollama = ProviderConfig::ollama("http://127.0.0.1:11434/", "gemma4:12b").handler();
        assert_eq!(ollama.provider, AiProvider::Ollama);
        assert_eq!(ollama.endpoint, "http://127.0.0.1:11434");
        assert_eq!(ollama.model, "gemma4:12b");

        let opencode = ProviderConfig::opencode("http://127.0.0.1:49374/", "secret", "opencode-go/deepseek-v4.1-flash").handler();
        assert_eq!(opencode.provider, AiProvider::OpenCode);
        assert_eq!(opencode.endpoint, "http://127.0.0.1:49374");
        assert_eq!(opencode.model, "opencode-go/deepseek-v4.1-flash");

        let claude = ProviderConfig::claude("https://api.anthropic.com/", "sk-test", "claude-sonnet-4-5").handler();
        assert_eq!(claude.provider, AiProvider::Claude);
        assert_eq!(claude.endpoint, "https://api.anthropic.com");
        assert_eq!(claude.model, "claude-sonnet-4-5");
    }

    #[test]
    fn claude_mock_roundtrip() {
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
                    let Ok(n) = stream.read(&mut tmp) else { break };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let headers = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                            for line in headers.lines() {
                                if let Some(v) = line.strip_prefix("content-length:") {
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
                let head = String::from_utf8_lossy(&buf[..end - 4]).to_string();
                let first = head.lines().next().unwrap_or("");
                let path = first.split_whitespace().nth(1).unwrap_or("");
                let auth_ok = head
                    .to_ascii_lowercase()
                    .contains("\r\nx-api-key: test-key");
                let (status, response, extra_headers) = if !auth_ok {
                    (
                        "401 Unauthorized",
                        json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
                        "",
                    )
                } else if path.starts_with("/v1/models") {
                    (
                        "200 OK",
                        json!({
                            "data": [{
                                "id": "claude-sonnet-4-5",
                                "display_name": "Claude Sonnet 4.5",
                                "type": "model"
                            }],
                            "has_more": false,
                            "last_id": "claude-sonnet-4-5"
                        }),
                        "",
                    )
                } else if path == "/v1/messages" {
                    let body = &buf[end..(end + content_length).min(buf.len())];
                    let request: Value =
                        serde_json::from_slice(body).unwrap_or(Value::Null);
                    let request_text = request.to_string();
                    let is_image = request
                        .pointer("/messages/0/content")
                        .map(|c| c.is_array())
                        .unwrap_or(false);
                    if request.get("temperature").is_some() {
                        (
                            "400 Bad Request",
                            json!({
                                "type": "error",
                                "error": {
                                    "type": "invalid_request_error",
                                    "message": "'temperature' is deprecated for this model."
                                }
                            }),
                            "",
                        )
                    } else if request_text.contains("RATE_MARKER") {
                        (
                            "429 Too Many Requests",
                            json!({
                                "type": "error",
                                "error": {
                                    "type": "rate_limit_error",
                                    "message": "Number of requests has exceeded your rate limit."
                                }
                            }),
                            "Retry-After: 7\r\n",
                        )
                    } else if request_text.contains("REFUSAL_MARKER") {
                        (
                            "200 OK",
                            json!({
                                "id": "msg_test",
                                "type": "message",
                                "role": "assistant",
                                "content": [{"type": "text", "text": "no"}],
                                "stop_reason": "refusal",
                                "usage": {"input_tokens": 5, "output_tokens": 1}
                            }),
                            "",
                        )
                    } else {
                        let (text, input, output) = if is_image {
                            ("img-ok", 20, 4)
                        } else {
                            ("txt-ok", 11, 5)
                        };
                        (
                            "200 OK",
                            json!({
                                "id": "msg_test",
                                "type": "message",
                                "role": "assistant",
                                "content": [{"type": "text", "text": text}],
                                "stop_reason": "end_turn",
                                "usage": {
                                    "input_tokens": input,
                                    "output_tokens": output,
                                    "cache_read_input_tokens": 2,
                                    "cache_creation_input_tokens": 3
                                }
                            }),
                            "",
                        )
                    }
                } else {
                    ("404 Not Found", json!({"error": {"message": "not found"}}), "")
                };
                let body = response.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let cfg = ProviderConfig::claude(
            format!("http://{addr}/"),
            "test-key",
            "claude-sonnet-4-5",
        );
        let handler = cfg.handler();
        assert_eq!(handler.health().unwrap(), "Claude API");
        let models = handler.list_models().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "claude-sonnet-4-5");
        assert_eq!(models[0].tier, "claude");
        assert_eq!(models[0].supports_vision, Some(true));

        let reply = handler
            .chat_text("You translate.", "Hello", 0.2, 128, false)
            .unwrap();
        assert_eq!(reply.text, "txt-ok");
        assert_eq!(reply.tokens.input, 11);
        assert_eq!(reply.tokens.output, 5);
        assert_eq!(reply.tokens.cache_read, 2);
        assert_eq!(reply.tokens.cache_write, 3);
        assert!(!reply.estimated);

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let image = handler
            .chat_image(&client, "Read image.", b"fake-png", 0.1, 64)
            .unwrap();
        assert_eq!(image.text, "img-ok");
        assert_eq!(image.tokens.input, 20);
        assert_eq!(image.tokens.output, 4);

        let limit = handler
            .chat_text("You translate.", "RATE_MARKER", 0.2, 128, false)
            .unwrap_err()
            .to_string();
        assert!(limit.contains("Claude rate limit"), "{limit}");
        assert!(limit.contains("exceeded your rate limit"), "{limit}");
        assert!(limit.contains("retry in 7s"), "{limit}");

        let refusal = handler
            .chat_text("You translate.", "REFUSAL_MARKER", 0.2, 128, false)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("Claude content policy refusal"), "{refusal}");

        assert!(claude_model_supports_vision("claude-sonnet-4-5"));
        assert!(!claude_model_supports_vision("claude-2.1"));

        stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(addr);
        let _ = server.join();
    }

    #[test]
    fn parses_go_usage_meters_and_reset_times() {
        let meter = parse_usage_meter(&json!({
            "status": "rate-limited",
            "percent": 100,
            "resetsAt": "2026-12-23T18:31:52.000Z"
        }))
        .unwrap();
        assert!(meter.limited);
        assert_eq!(meter.percent_left(), 0.0);
        assert_eq!(
            meter.resets_at_ms.map(format_unix_ms_utc).as_deref(),
            Some("2026-12-23 18:31 UTC")
        );

        let go = parse_go_usage(&json!({
            "rolling": {"status": "ok", "percent": 4, "resetsAt": "2026-12-23T18:31:52.000Z"},
            "weekly": {"status": "ok", "percent": 28, "resetsAt": 1798416000000u64},
            "monthly": {"status": "rate-limited", "percent": 100, "resetsAt": 1800107489000u64}
        }))
        .unwrap();
        assert!(!go.rolling.limited);
        assert_eq!(go.rolling.percent_left(), 96.0);
        assert!(go.monthly.limited);
        let usage = ProviderUsage {
            go: Some(go),
            ..Default::default()
        };
        let message = usage.go_limit_message().unwrap();
        assert!(message.contains("monthly 100%"));
    }

    #[test]
    fn provider_serde_roundtrip_and_parse() {
        assert_eq!(AiProvider::default(), AiProvider::Ollama);
        assert_eq!(AiProvider::parse("OpenCode"), AiProvider::OpenCode);
        assert_eq!(AiProvider::parse("ollama"), AiProvider::Ollama);
        assert_eq!(AiProvider::parse("Anthropic"), AiProvider::Claude);
        let encoded = serde_json::to_string(&AiProvider::OpenCode).unwrap();
        assert_eq!(encoded, "\"opencode\"");
        let decoded: AiProvider = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, AiProvider::OpenCode);
        let encoded = serde_json::to_string(&AiProvider::Claude).unwrap();
        assert_eq!(encoded, "\"claude\"");
        let decoded: AiProvider = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, AiProvider::Claude);
    }
}
