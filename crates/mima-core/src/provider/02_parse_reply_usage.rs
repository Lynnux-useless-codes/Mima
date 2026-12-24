fn parse_reply_usage(value: &Value) -> Option<UsageTokens> {
    let input = value
        .get("input")
        .or_else(|| value.get("input_tokens"))
        .or_else(|| value.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let output = value
        .get("output")
        .or_else(|| value.get("output_tokens"))
        .or_else(|| value.get("completion_tokens"))
        .and_then(Value::as_u64);
    match (input, output) {
        (None, None) => None,
        _ => Some(UsageTokens {
            input: input.unwrap_or(0),
            output: output.unwrap_or(0),
            reasoning: value.get("reasoning").and_then(Value::as_u64).unwrap_or(0),
            ..Default::default()
        }),
    }
}

/// Raw provider settings as persisted by the app.
#[derive(Clone, Debug)]
pub struct ProviderConfig {
    pub provider: AiProvider,
    /// Ollama base URL, or OpenCode server URL. Empty for OpenCode means
    /// "use the local background service".
    pub endpoint: String,
    /// OpenCode server password (Basic auth username is `opencode`).
    /// Empty means "read from the local OpenCode service registration".
    pub password: String,
    /// Ollama model name, or `providerID/modelID` for OpenCode.
    pub model: String,
}

impl ProviderConfig {
    pub fn ollama(endpoint: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: AiProvider::Ollama,
            endpoint: endpoint.into(),
            password: String::new(),
            model: model.into(),
        }
    }

    pub fn opencode(
        endpoint: impl Into<String>,
        password: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider: AiProvider::OpenCode,
            endpoint: endpoint.into(),
            password: password.into(),
            model: model.into(),
        }
    }

    pub fn claude(
        endpoint: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider: AiProvider::Claude,
            endpoint: endpoint.into(),
            password: api_key.into(),
            model: model.into(),
        }
    }

    /// Resolve the active provider into a ready-to-use handler.
    ///
    /// This is the single place that maps a provider id to its backend
    /// implementation. Future providers (for example a generic
    /// OpenAI-compatible API) plug in here.
    pub fn handler(&self) -> ProviderHandler {
        match self.provider {
            AiProvider::Ollama => {
                let endpoint = if self.endpoint.trim().is_empty() {
                    "http://127.0.0.1:11434".to_string()
                } else {
                    normalize_endpoint(&self.endpoint)
                };
                let backend = Box::new(OllamaBackend {
                    endpoint: endpoint.clone(),
                });
                ProviderHandler {
                    provider: AiProvider::Ollama,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
            AiProvider::OpenCode => {
                let explicit_endpoint = !self.endpoint.trim().is_empty();
                let service = discover_opencode_service();
                let endpoint = if explicit_endpoint {
                    self.endpoint.clone()
                } else {
                    service
                        .as_ref()
                        .map(|s| s.url.clone())
                        .unwrap_or_else(|| "http://127.0.0.1:49374".into())
                };
                let endpoint = normalize_endpoint(&endpoint);
                let mut password = self.password.clone();
                if password.trim().is_empty() {
                    if let Some(service) = service {
                        if !explicit_endpoint
                            || normalize_endpoint(&service.url) == endpoint
                        {
                            password = service.password;
                        }
                    }
                }
                let backend = Box::new(OpenCodeBackend {
                    endpoint: endpoint.clone(),
                    password,
                });
                ProviderHandler {
                    provider: AiProvider::OpenCode,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
            AiProvider::Claude => {
                let endpoint = if self.endpoint.trim().is_empty() {
                    "https://api.anthropic.com".to_string()
                } else {
                    normalize_endpoint(&self.endpoint)
                };
                let backend = Box::new(ClaudeBackend {
                    endpoint: endpoint.clone(),
                    api_key: self.password.clone(),
                });
                ProviderHandler {
                    provider: AiProvider::Claude,
                    endpoint,
                    model: self.model.clone(),
                    backend,
                }
            }
        }
    }

    // Convenience delegates so callers can keep working with a config value
    // while the actual protocol implementation stays in its backend.
    pub fn health(&self) -> Result<String> {
        self.handler().health()
    }

    pub fn list_models(&self) -> Result<Vec<ProviderModel>> {
        self.handler().list_models()
    }

    pub fn require_vision(&self) -> Result<()> {
        self.handler().require_vision()
    }

    pub fn chat_text_reply(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        self.handler()
            .chat_text(system, user, temperature, num_predict, think)
    }

    pub fn chat_text(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<String> {
        Ok(self
            .chat_text_reply(system, user, temperature, num_predict, think)?
            .text)
    }

    pub fn chat_image_reply(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        self.handler()
            .chat_image(client, prompt, image_bytes, temperature, num_predict)
    }

    pub fn chat_image(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<String> {
        Ok(self
            .chat_image_reply(client, prompt, image_bytes, temperature, num_predict)?
            .text)
    }

    /// Fetch usage/limit info for the active provider (empty for providers
    /// without a usage API).
    pub fn usage(&self) -> Result<ProviderUsage> {
        self.handler().usage()
    }
}

fn normalize_endpoint(endpoint: &str) -> String {
    endpoint.trim().trim_end_matches('/').to_string()
}

/// Active, resolved provider handler. Every AI feature goes through this.
pub struct ProviderHandler {
    pub provider: AiProvider,
    pub endpoint: String,
    pub model: String,
    backend: Box<dyn ProviderBackend>,
}

impl ProviderHandler {
    pub fn health(&self) -> Result<String> {
        self.backend.health()
    }

    pub fn list_models(&self) -> Result<Vec<ProviderModel>> {
        self.backend.list_models()
    }

    pub fn require_vision(&self) -> Result<()> {
        self.backend.require_vision(&self.model)
    }

    pub fn chat_text(
        &self,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        self.backend.chat_text(
            &self.model,
            system,
            user,
            temperature,
            num_predict,
            think,
        )
    }

    pub fn chat_image(
        &self,
        client: &Client,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        self.backend
            .chat_image(client, &self.model, prompt, image_bytes, temperature, num_predict)
    }

    pub fn usage(&self) -> Result<ProviderUsage> {
        self.backend.usage(&self.model)
    }
}

/// One AI backend implementation.
pub trait ProviderBackend: Send + Sync {
    fn health(&self) -> Result<String>;
    fn list_models(&self) -> Result<Vec<ProviderModel>>;
    fn require_vision(&self, model: &str) -> Result<()>;
    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply>;
    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply>;
    fn usage(&self, _model: &str) -> Result<ProviderUsage> {
        Ok(ProviderUsage::default())
    }
}

fn http_client(timeout_secs: u64) -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()?)
}

fn unreachable_or_other(provider: AiProvider, endpoint: &str, err: reqwest::Error) -> anyhow::Error {
    if err.is_connect() || err.is_timeout() {
        anyhow::Error::new(ProviderUnreachable {
            provider,
            url: endpoint.to_string(),
            detail: err.to_string(),
        })
    } else {
        anyhow!("{} request failed: {err}", provider.label())
    }
}

fn status_error(label: &str, status: reqwest::StatusCode, body: &str, limit: usize) -> anyhow::Error {
    let snippet: String = body.chars().take(limit).collect();
    anyhow!("{label} {status}: {snippet}")
}

fn short_preview(text: &str, max_chars: usize) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let trimmed = one_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn format_retry_duration(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 86400 {
        format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
    } else if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

// ─── Ollama backend ──────────────────────────────────────────────────────

