impl ProviderBackend for OpenCodeBackend {
    fn health(&self) -> Result<String> {
        let client = http_client(10)?;
        let resp = self.request(&client, Method::GET, "/api/info", None)?;
        #[derive(Deserialize)]
        struct InfoResponse {
            #[serde(default)]
            version: String,
        }
        let body = resp
            .json::<InfoResponse>()
            .map_err(|e| anyhow!("Unexpected response from OpenCode /api/info: {e}"))?;
        Ok(body.version)
    }

    fn list_models(&self) -> Result<Vec<ProviderModel>> {
        #[derive(Deserialize, Default)]
        struct Capabilities {
            #[serde(default)]
            input: Vec<String>,
        }
        #[derive(Deserialize)]
        struct OpenCodeCost {
            #[serde(default)]
            input: f64,
            #[serde(default)]
            output: f64,
        }
        #[derive(Deserialize)]
        struct OpenCodeModel {
            id: String,
            #[serde(rename = "providerID", default)]
            provider_id: String,
            #[serde(default)]
            name: String,
            #[serde(default = "default_true")]
            enabled: bool,
            #[serde(default)]
            capabilities: Capabilities,
            #[serde(default)]
            cost: Vec<OpenCodeCost>,
        }
        fn default_true() -> bool {
            true
        }
        #[derive(Deserialize)]
        struct ModelsResponse {
            #[serde(default)]
            data: Vec<OpenCodeModel>,
        }
        let client = http_client(10)?;
        let resp = self.request(&client, Method::GET, "/api/model", None)?;
        let body: ModelsResponse = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode /api/model: {e}"))?;
        let mut models: Vec<ProviderModel> = body
            .data
            .into_iter()
            .filter(|m| m.enabled)
            .filter_map(|m| {
                let provider = if m.provider_id.is_empty() {
                    "opencode".to_string()
                } else {
                    m.provider_id.clone()
                };
                // Free `opencode/*` models are CLI-app only and cannot be
                // called through the API/server, so don't offer them here.
                if provider.eq_ignore_ascii_case("opencode") {
                    return None;
                }
                let id = if m.provider_id.is_empty() {
                    m.id.clone()
                } else {
                    format!("{}/{}", m.provider_id, m.id)
                };
                let vision = m
                    .capabilities
                    .input
                    .iter()
                    .any(|kind| kind.eq_ignore_ascii_case("image"));
                let tier = match provider.as_str() {
                    "opencode-go" => "go",
                    other => other,
                }
                .to_string();
                let input_cost = m.cost.first().map(|c| c.input);
                let output_cost = m.cost.first().map(|c| c.output);
                Some(ProviderModel {
                    name: if m.name.is_empty() {
                        id.clone()
                    } else {
                        m.name
                    },
                    id,
                    provider,
                    supports_vision: Some(vision),
                    tier,
                    input_cost,
                    output_cost,
                })
            })
            .collect();
        models.sort_by(|a, b| a.provider.cmp(&b.provider).then(a.id.cmp(&b.id)));
        Ok(models)
    }

    fn require_vision(&self, model: &str) -> Result<()> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let wanted = format!("{provider_id}/{model_id}");
        let models = self.list_models()?;
        let Some(found) = models.iter().find(|m| m.id == wanted) else {
            bail!(
                "Model \"{wanted}\" is not available in OpenCode at {}. Select another model in Settings.",
                self.endpoint
            );
        };
        if found.supports_vision == Some(false) {
            bail!(
                "Model \"{wanted}\" does not support image input, so it cannot read text from images. Choose a vision-capable OpenCode model in Settings."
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
        _num_predict: u32,
        _think: bool,
    ) -> Result<ProviderReply> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let client = http_client(600)?;
        let prompt = if system.trim().is_empty() {
            user.to_string()
        } else {
            format!("{system}\n\n---\n\n{user}")
        };
        let prompt_estimate = estimate_tokens(&prompt);
        let body = json!({
            "prompt": prompt,
            "model": {
                "id": model_id,
                "providerID": provider_id,
            },
        });
        let resp = self.request(
            &client,
            Method::POST,
            "/api/experimental/generate/text",
            Some(&body),
        )?;
        let value: Value = resp
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode generate/text: {e}"))?;
        let data = value.get("data");
        let text = data
            .and_then(|d| d.get("text"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow!("OpenCode response did not contain data.text"))?;
        // OpenCode's stateless response has no usage object today; use it if
        // a future server adds one, otherwise record a clearly-marked estimate.
        if let Some(tokens) = data.and_then(|d| d.get("usage")).and_then(parse_reply_usage) {
            Ok(ProviderReply {
                text,
                tokens,
                estimated: false,
            })
        } else {
            Ok(ProviderReply {
                text: text.clone(),
                tokens: UsageTokens {
                    input: prompt_estimate,
                    output: estimate_tokens(&text),
                    ..Default::default()
                },
                estimated: true,
            })
        }
    }

    /// OpenCode's stateless generate endpoint is text-only. For images we use
    /// a temporary session with every tool permission denied, attach the image
    /// as a data URL, wait for the reply, read the assistant text, and delete
    /// the session. Deny-all keeps untrusted game image text away from tools.
    fn chat_image(
        &self,
        client: &Client,
        model: &str,
        prompt: &str,
        image_bytes: &[u8],
        _temperature: f32,
        _num_predict: u32,
    ) -> Result<ProviderReply> {
        let (provider_id, model_id) = Self::parse_model_ref(model)?;
        let created = self.request(
            client,
            Method::POST,
            "/api/session",
            Some(&json!({
                "title": "Mima image text OCR",
                "model": {
                    "id": model_id,
                    "providerID": provider_id,
                },
                "permissions": [
                    { "action": "*", "resource": "*", "effect": "deny" }
                ],
            })),
        )?;
        let created: Value = created
            .json()
            .map_err(|e| anyhow!("Unexpected response from OpenCode session create: {e}"))?;
        let session_id = created
            .get("data")
            .and_then(|d| d.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("OpenCode session create response did not contain an id"))?
            .to_string();

        let encoded = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let result = (|| -> Result<ProviderReply> {
            let image_uri = format!("data:image/png;base64,{encoded}");
            self.request(
                client,
                Method::POST,
                &format!("/api/session/{session_id}/prompt"),
                Some(&json!({
                    "text": prompt,
                    "files": [{ "uri": image_uri, "name": "image.png" }],
                })),
            )?;
            self.request(
                client,
                Method::POST,
                &format!("/api/experimental/session/{session_id}/wait"),
                Some(&json!({})),
            )?;
            let messages = self.request(
                client,
                Method::GET,
                &format!("/api/session/{session_id}/message?order=asc"),
                None,
            )?;
            let messages: Value = messages.json().map_err(|e| {
                anyhow!("Unexpected response from OpenCode session messages: {e}")
            })?;
            let found = messages
                .get("data")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().rev().find_map(|item| {
                        if item.get("type").and_then(Value::as_str) != Some("assistant") {
                            return None;
                        }
                        let parts: Vec<String> = item
                            .get("content")
                            .and_then(Value::as_array)
                            .map(|parts| {
                                parts
                                    .iter()
                                    .filter_map(|part| {
                                        if part.get("type").and_then(Value::as_str) == Some("text")
                                        {
                                            part.get("text")
                                                .and_then(Value::as_str)
                                                .map(str::to_string)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if parts.is_empty() {
                            None
                        } else {
                            Some((parts.join("\n"), parse_tokens(item.get("tokens"))))
                        }
                    })
                });
            let (text, tokens) = found.ok_or_else(|| {
                anyhow!("OpenCode returned no assistant text from the vision model")
            })?;
            Ok(ProviderReply {
                text,
                tokens,
                estimated: false,
            })
        })();

        let _ = self
            .request(
                client,
                Method::DELETE,
                &format!("/api/session/{session_id}"),
                None,
            )
            .map(|_| ());
        result
    }

    fn usage(&self, model: &str) -> Result<ProviderUsage> {
        let client = http_client(15)?;
        let mut out = ProviderUsage::default();
        let mut notes: Vec<String> = Vec::new();
        let mut limits_error: Option<String> = None;

        match self.try_json(&client, "/api/experimental/usage/limits") {
            Ok(value) => {
                if let Some(data) = value.get("data").filter(|d| !d.is_null()) {
                    if let Some(workspace) = data.get("workspace") {
                        out.workspace_name = workspace
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        out.usage_url = workspace
                            .get("usageURL")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                    }
                    if let Some(go) = data.get("go").and_then(parse_go_usage) {
                        out.go = Some(go);
                    }
                    out.budgets = parse_budgets(data);
                }
            }
            Err(e) => limits_error = Some(e.to_string()),
        }

        // Go API-key users have no Console metadata on the local limits route;
        // query the gateway usage endpoint directly with the stored Go key.
        if out.go.is_none() {
            if let Some(go) = self.fetch_go_usage_external(&client) {
                out.go = Some(go);
            }
        }

        match self.try_json(&client, "/api/experimental/session/stats") {
            Ok(stats) => {
                if let Some(data) = stats.get("data") {
                    out.session_tokens = Some(parse_tokens(data.get("tokens")));
                    out.session_cost = data.get("cost").and_then(Value::as_f64);
                    out.session_count = data.get("sessions").and_then(Value::as_u64);
                    out.selected_model = parse_session_model_usage(&stats, model);
                }
            }
            Err(e) => notes.push(format!("Session token stats unavailable: {e}")),
        }

        if out.go.is_none() {
            match limits_error {
                Some(e) => notes.push(format!(
                    "OpenCode Go usage unavailable: {e} (OpenCode Go requires a Go subscription/credential; free `opencode/*` models are CLI-only)"
                )),
                None => notes.push(
                    "OpenCode Go usage unavailable — no OpenCode Go credential on this server (free `opencode/*` models are CLI-only)".into(),
                ),
            }
        }
        if !notes.is_empty() {
            out.note = Some(notes.join(" · "));
        }
        Ok(out)
    }
}

// ─── Claude (Anthropic) backend ────────────────────────────────────────

