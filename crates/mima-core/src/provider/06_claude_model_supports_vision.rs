/// Anthropic's Messages API accepts image input on Claude 3 and newer models;
/// only retired Claude 1/2/Instant ids are text-only.
fn claude_model_supports_vision(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    !(id.starts_with("claude-1")
        || id.starts_with("claude-2")
        || id.starts_with("claude-instant"))
}

struct ClaudeBackend {
    endpoint: String,
    api_key: String,
}

impl ClaudeBackend {
    fn ensure_key(&self) -> Result<()> {
        if self.api_key.trim().is_empty() {
            bail!("Claude API key is not set — enter it in Settings.");
        }
        Ok(())
    }

    fn request(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response> {
        self.ensure_key()?;
        let url = format!("{}{}", self.endpoint, path);
        let mut req = client
            .request(method, &url)
            .header("x-api-key", self.api_key.trim())
            .header("anthropic-version", "2023-06-01");
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req
            .send()
            .map_err(|e| unreachable_or_other(AiProvider::Claude, &self.endpoint, e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<f64>().ok());
            let body = resp.text().unwrap_or_default();
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| short_preview(&body, 400));
            if status.as_u16() == 401 {
                bail!(
                    "Claude authentication failed at {} — check the API key in Settings",
                    self.endpoint
                );
            }
            if status.as_u16() == 429 {
                let retry = retry_after
                    .map(|s| format_retry_duration((s.max(0.0) * 1000.0) as u64))
                    .map(|t| format!(" (retry in {t})"))
                    .unwrap_or_default();
                bail!("Claude rate limit: {message}{retry}");
            }
            bail!("Claude {status}: {message}");
        }
        Ok(resp)
    }

    fn parse_reply(resp: Response) -> Result<ProviderReply> {
        let value: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Claude /v1/messages: {e}"))?;
        let mut parts = Vec::new();
        let mut refusal: Option<String> = None;
        if let Some(content) = value.get("content").and_then(Value::as_array) {
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            parts.push(text.to_string());
                        }
                    }
                    Some("refusal") => {
                        refusal = Some(
                            block
                                .get("refusal")
                                .or_else(|| block.get("text"))
                                .and_then(Value::as_str)
                                .unwrap_or("request refused")
                                .to_string(),
                        );
                    }
                    _ => {}
                }
            }
        }
        if let Some(refusal) = refusal {
            bail!("Claude content policy refusal: {refusal}");
        }
        let text = parts.join("\n");
        if value.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
            let reason = if text.trim().is_empty() {
                "request refused".to_string()
            } else {
                short_preview(&text, 240)
            };
            bail!("Claude content policy refusal: {reason}");
        }
        let usage = value.get("usage");
        let count = |key: &str| {
            usage
                .and_then(|u| u.get(key))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        Ok(ProviderReply {
            text,
            tokens: UsageTokens {
                input: count("input_tokens"),
                output: count("output_tokens"),
                reasoning: 0,
                cache_read: count("cache_read_input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
            },
            estimated: false,
        })
    }

    fn message_request(
        &self,
        client: &Client,
        model: &str,
        system: Option<&str>,
        content: Value,
        max_tokens: u32,
    ) -> Result<ProviderReply> {
        let mut body = serde_json::Map::new();
        body.insert("model".into(), json!(model));
        body.insert("max_tokens".into(), json!(max_tokens.max(1)));
        // Newer Claude models reject the `temperature` parameter as deprecated,
        // so omit it and use the API default for all models.
        if let Some(system) = system.filter(|s| !s.trim().is_empty()) {
            body.insert("system".into(), json!(system));
        }
        body.insert(
            "messages".into(),
            json!([{ "role": "user", "content": content }]),
        );
        let resp = self.request(
            client,
            Method::POST,
            "/v1/messages",
            Some(&Value::Object(body)),
        )?;
        Self::parse_reply(resp)
    }
}

impl ProviderBackend for ClaudeBackend {
    fn health(&self) -> Result<String> {
        let client = http_client(10)?;
        self.request(&client, Method::GET, "/v1/models?limit=1", None)?;
        Ok("Claude API".into())
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        let client = http_client(20)?;
        let mut models = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut after: Option<String> = None;
        for _ in 0..20 {
            let path = match &after {
                Some(after) => format!("/v1/models?limit=1000&after_id={after}"),
                None => "/v1/models?limit=1000".to_string(),
            };
            let resp = self.request(&client, Method::GET, &path, None)?;
            let value: Value = resp
                .json()
                .map_err(|e| anyhow!("Unexpected response from Claude /v1/models: {e}"))?;
            if let Some(data) = value.get("data").and_then(Value::as_array) {
                for item in data {
                    let Some(id) = item.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if id.trim().is_empty() || !seen.insert(id.to_string()) {
                        continue;
                    }
                    let name = item
                        .get("display_name")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string();
                    models.push(ProviderModel {
                        id: id.to_string(),
                        name,
                        provider: "claude".into(),
                        supports_vision: Some(claude_model_supports_vision(id)),
                        tier: "claude".into(),
                        input_cost: None,
                        output_cost: None,
                    });
                }
            }
            let has_more = value
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let last_id = value
                .get("last_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            match (has_more, last_id) {
                (true, Some(last_id)) if last_id != after.clone().unwrap_or_default() => {
                    after = Some(last_id);
                }
                _ => break,
            }
        }
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        if model.trim().is_empty() {
            bail!("Select a Claude model in Settings first.");
        }
        if !claude_model_supports_vision(model) {
            bail!(
                "Model \"{model}\" does not support image input, so it cannot read text from images. Choose a vision-capable Claude model in Settings."
            );
        }
        Ok(())
    }

    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        _temperature: f32,
        num_predict: u32,
        _think: bool,
    ) -> Result<ProviderReply> {
        let client = http_client(600)?;
        self.message_request(
            &client,
            model,
            Some(system),
            json!(user),
            num_predict,
        )
    }

    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        _temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let content = json!([
            {
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": "image/png",
                    "data": encoded,
                }
            },
            { "type": "text", "text": prompt }
        ]);
        self.message_request(
            client,
            model,
            None,
            content,
            num_predict,
        )
    }
}

/// The provider host could not be reached at all (as opposed to the model
/// returning a bad answer). Returned by [`ProviderHandler::chat_text`] so a
/// translation run can abort instead of retrying every remaining batch
/// against a dead backend.
#[derive(Debug)]
pub struct ProviderUnreachable {
    pub provider: AiProvider,
    pub url: String,
    pub detail: String,
}

impl std::fmt::Display for ProviderUnreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.provider {
            AiProvider::Ollama => write!(
                f,
                "Ollama is not reachable at {} — start it with `ollama serve`",
                self.url
            ),
            AiProvider::OpenCode => write!(
                f,
                "OpenCode is not reachable at {} — start it with `opencode serve`",
                self.url
            ),
            AiProvider::Claude => write!(
                f,
                "Claude is not reachable at {} — check the network and API base URL",
                self.url
            ),
        }
    }
}

impl std::error::Error for ProviderUnreachable {}

