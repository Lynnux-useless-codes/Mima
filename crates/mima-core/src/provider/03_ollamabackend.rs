struct OllamaBackend {
    endpoint: String,
}

#[derive(Serialize)]
struct OllamaChatMessage {
    role: String,
    content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<String>,
}

#[derive(Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<OllamaChatMessage>,
    stream: bool,
    think: bool,
    options: Value,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    message: OllamaChatMessageRes,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
}

#[derive(Deserialize)]
struct OllamaChatMessageRes {
    #[serde(default)]
    content: String,
}

impl OllamaBackend {
    fn url(&self, path: &str) -> String {
        format!("{}{}", self.endpoint, path)
    }

    fn send(&self, req: RequestBuilder) -> Result<Response> {
        let url = self.endpoint.clone();
        req.send()
            .map_err(|e| unreachable_or_other(AiProvider::Ollama, &url, e))
    }

    fn parse_chat_response(resp: Response) -> Result<ProviderReply> {
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            return Err(status_error("Ollama", status, &body, 400));
        }
        let body: OllamaChatResponse = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Ollama /api/chat: {e}"))?;
        Ok(ProviderReply {
            text: body.message.content,
            tokens: UsageTokens {
                input: body.prompt_eval_count,
                output: body.eval_count,
                ..Default::default()
            },
            estimated: false,
        })
    }

    fn chat(&self, timeout_secs: u64, request: OllamaChatRequest) -> Result<ProviderReply> {
        let client = http_client(timeout_secs)?;
        let resp = self.send(client.post(self.url("/api/chat")).json(&request))?;
        Self::parse_chat_response(resp)
    }
}

impl ProviderBackend for OllamaBackend {
    fn health(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct VersionResponse {
            #[serde(default)]
            version: String,
        }
        let client = http_client(5)?;
        let resp = self.send(client.get(self.url("/api/version")))?;
        if !resp.status().is_success() {
            bail!("Ollama returned {}", resp.status());
        }
        let body: VersionResponse = resp.json()?;
        Ok(body.version)
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        #[derive(Deserialize)]
        struct TagsModel {
            name: String,
        }
        #[derive(Deserialize)]
        struct TagsResponse {
            #[serde(default)]
            models: Vec<TagsModel>,
        }
        let client = http_client(60)?;
        let resp = self.send(client.get(self.url("/api/tags")))?;
        if !resp.status().is_success() {
            bail!("Ollama returned {}", resp.status());
        }
        let body: TagsResponse = resp.json()?;
        let mut models: Vec<ProviderModel> = body
            .models
            .into_iter()
            .map(|m| ProviderModel {
                id: m.name.clone(),
                name: m.name,
                provider: "ollama".into(),
                supports_vision: None,
                tier: "local".into(),
                input_cost: None,
                output_cost: None,
            })
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        let model = model.trim();
        if model.is_empty() {
            bail!("Select an Ollama vision model in Settings first.");
        }
        let client = http_client(60)?;
        let resp = self.send(
            client
                .post(self.url("/api/show"))
                .json(&json!({ "model": model })),
        )?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            let lower = body.to_ascii_lowercase();
            if status.as_u16() == 404 || lower.contains("not found") {
                bail!(
                    "Model \"{model}\" is not installed in Ollama at {}. Pull it with `ollama pull {model}` or choose another model in Settings.",
                    self.endpoint
                );
            }
            return Err(status_error("Ollama", status, &body, 300));
        }
        let show: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from Ollama /api/show: {e}"))?;
        if !show_supports_vision(&show) {
            bail!(
                "Model \"{model}\" does not support vision, so it cannot read text from images. Choose a vision-capable model in Settings (for example a LLaVA, Qwen-VL or llama3.2-vision model)."
            );
        }
        Ok(())
    }

    fn chat_text(
        &self,
        model: &str,
        system: &str,
        user: &str,
        temperature: f32,
        num_predict: u32,
        think: bool,
    ) -> Result<ProviderReply> {
        let request = OllamaChatRequest {
            model: model.to_string(),
            messages: vec![
                OllamaChatMessage {
                    role: "system".into(),
                    content: system.to_string(),
                    images: Vec::new(),
                },
                OllamaChatMessage {
                    role: "user".into(),
                    content: user.to_string(),
                    images: Vec::new(),
                },
            ],
            stream: false,
            think,
            options: json!({
                "temperature": temperature,
                "num_predict": num_predict,
            }),
        };
        self.chat(600, request)
    }

    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        temperature: f32,
        num_predict: u32,
    ) -> Result<ProviderReply> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let request = OllamaChatRequest {
            model: model.to_string(),
            messages: vec![OllamaChatMessage {
                role: "user".into(),
                content: prompt.to_string(),
                images: vec![encoded],
            }],
            stream: false,
            think: false,
            options: json!({
                "temperature": temperature,
                "num_predict": num_predict,
            }),
        };
        let resp = self.send(client.post(self.url("/api/chat")).json(&request))?;
        Self::parse_chat_response(resp)
    }
}

// ─── OpenCode backend ────────────────────────────────────────────────────

struct OpenCodeBackend {
    endpoint: String,
    password: String,
}

