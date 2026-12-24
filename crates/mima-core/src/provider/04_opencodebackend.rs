impl OpenCodeBackend {
    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        if self.password.is_empty() {
            req
        } else {
            req.basic_auth("opencode", Some(self.password.clone()))
        }
    }

    fn request(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response> {
        let url = format!("{}{}", self.endpoint, path);
        let mut req = self.auth(client.request(method, &url));
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req
            .send()
            .map_err(|e| unreachable_or_other(AiProvider::OpenCode, &self.endpoint, e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            if status.as_u16() == 401 {
                bail!(
                    "OpenCode authentication failed at {} — check the OpenCode password in Settings",
                    self.endpoint
                );
            }
            if let Ok(value) = serde_json::from_str::<Value>(&body) {
                if let Some(message) = value.get("message").and_then(Value::as_str) {
                    let inner_status = value.get("status").and_then(Value::as_u64);
                    let reason = value.get("reason").and_then(Value::as_str);
                    if status.as_u16() == 429
                        || inner_status == Some(429)
                        || reason == Some("rate_limit")
                    {
                        let retry = value
                            .get("retryAfterMs")
                            .and_then(Value::as_u64)
                            .map(format_retry_duration)
                            .map(|t| format!(" (retry in {t})"))
                            .unwrap_or_default();
                        bail!("OpenCode rate limit: {message}{retry}");
                    }
                    bail!("OpenCode {status}: {message}");
                }
            }
            return Err(status_error("OpenCode", status, &body, 400));
        }
        Ok(resp)
    }

    fn parse_model_ref(model: &str) -> Result<(String, String)> {
        let model = model.trim();
        if model.is_empty() {
            bail!("Select an OpenCode model in Settings first.");
        }
        let (provider, id) = model
            .split_once('/')
            .filter(|(p, m)| !p.is_empty() && !m.is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "OpenCode model \"{model}\" must use the provider/model format (for example opencode-go/deepseek-v4.1-flash)."
                )
            })?;
        if provider.eq_ignore_ascii_case("opencode") {
            bail!(
                "OpenCode free models (`opencode/*`) only work in the OpenCode CLI app and are not available through the API/server. Select an `opencode-go/*` model or another configured provider in Settings."
            );
        }
        Ok((provider.to_string(), id.to_string()))
    }

    fn try_json(&self, client: &Client, path: &str) -> Result<Value> {
        let resp = self.request(client, Method::GET, path, None)?;
        resp.json::<Value>()
            .map_err(|e| anyhow!("Unexpected response from OpenCode {path}: {e}"))
    }

    /// Fetch the Go plan meters directly from OpenCode's gateway using the
    /// stored `opencode-go` credential. The local `/api/experimental/usage/limits`
    /// endpoint only returns Go usage when signed in to a Console workspace, so
    /// API-key users need this fallback. Falls back to the `opencode`
    /// credential when it carries an org/console metadata entry.
    fn fetch_go_usage_external(&self, client: &Client) -> Option<GoUsage> {
        let creds = self.try_json(client, "/api/credential").ok()?;
        let entries = creds.get("data")?.as_array()?;
        let mut candidates: Vec<&Value> = Vec::new();
        for integration in ["opencode-go", "opencode"] {
            if let Some(entry) = entries.iter().find(|entry| {
                entry.get("integrationID").and_then(Value::as_str) == Some(integration)
                    && entry.get("active").and_then(Value::as_bool).unwrap_or(true)
                    && entry
                        .get("value")
                        .and_then(|v| v.get("type"))
                        .and_then(Value::as_str)
                        == Some("key")
                    && entry
                        .get("value")
                        .and_then(|v| v.get("key"))
                        .and_then(Value::as_str)
                        .map(|k| !k.is_empty())
                        .unwrap_or(false)
            }) {
                candidates.push(entry);
            }
        }
        for entry in candidates {
            let value = entry.get("value")?;
            let Some(key) = value.get("key").and_then(Value::as_str) else {
                continue;
            };
            let metadata = value.get("metadata");
            let server = metadata
                .and_then(|m| m.get("server"))
                .and_then(Value::as_str)
                .unwrap_or("https://opencode.ai/console");
            let origin = url_origin(server);
            let url = format!("{origin}/zen/go/v1/usage");
            let mut req = client.get(&url).bearer_auth(key);
            if let Some(org) = metadata
                .and_then(|m| m.get("orgID"))
                .and_then(Value::as_str)
            {
                req = req.header("x-opencode-org-id", org);
            }
            let Ok(resp) = req.send() else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(body) = resp.json::<Value>() else {
                continue;
            };
            if let Some(usage) = body.get("usage").and_then(parse_go_usage) {
                return Some(usage);
            }
        }
        None
    }
}

fn url_origin(url: &str) -> String {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        let host = rest.split('/').next().unwrap_or(rest);
        format!("{scheme}://{host}")
    } else {
        "https://opencode.ai".to_string()
    }
}

fn parse_usage_meter(value: &Value) -> Option<UsageMeter> {
    let percent = value.get("percent").and_then(Value::as_f64)?;
    let limited = value
        .get("limited")
        .and_then(Value::as_bool)
        .or_else(|| {
            value
                .get("status")
                .and_then(Value::as_str)
                .map(|s| !s.eq_ignore_ascii_case("ok"))
        })
        .unwrap_or(false)
        || percent >= 100.0;
    Some(UsageMeter {
        percent: percent.clamp(0.0, 100.0),
        limited,
        resets_at_ms: parse_reset_ms(value.get("resetsAt")),
    })
}

fn parse_go_usage(value: &Value) -> Option<GoUsage> {
    Some(GoUsage {
        rolling: parse_usage_meter(value.get("rolling")?)?,
        weekly: parse_usage_meter(value.get("weekly")?)?,
        monthly: parse_usage_meter(value.get("monthly")?)?,
    })
}

fn parse_tokens(value: Option<&Value>) -> UsageTokens {
    let Some(value) = value else {
        return UsageTokens::default();
    };
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let cache = value.get("cache");
    UsageTokens {
        input: count("input"),
        output: count("output"),
        reasoning: count("reasoning"),
        cache_read: cache
            .and_then(|c| c.get("read"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_write: cache
            .and_then(|c| c.get("write"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

fn parse_session_model_usage(stats: &Value, model: &str) -> Option<ModelUsageSummary> {
    let (provider_id, model_id) = model.trim().split_once('/')?;
    let models = stats.get("data")?.get("models")?.as_array()?;
    let mut found = false;
    let mut summary = ModelUsageSummary {
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        ..Default::default()
    };
    for entry in models {
        let m = entry.get("model")?;
        if m.get("providerID").and_then(Value::as_str) != Some(provider_id)
            || m.get("id").and_then(Value::as_str) != Some(model_id)
        {
            continue;
        }
        found = true;
        summary.steps = summary
            .steps
            .saturating_add(entry.get("steps").and_then(Value::as_u64).unwrap_or(0));
        summary.tokens.add(&parse_tokens(entry.get("tokens")));
        summary.cost += entry.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
    }
    found.then_some(summary)
}

fn parse_budgets(data: &Value) -> Vec<UsageBudget> {
    let Some(items) = data.get("budgets").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|b| UsageBudget {
            id: b
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            limit_usd: b.get("limit").and_then(Value::as_f64).unwrap_or(0.0),
            spent_usd: b.get("spent").and_then(Value::as_f64).unwrap_or(0.0),
            resets_at_ms: parse_reset_ms(b.get("resetsAt")),
            models: b
                .get("models")
                .and_then(Value::as_array)
                .map(|models| {
                    models
                        .iter()
                        .filter_map(|m| {
                            m.get("name")
                                .or_else(|| m.get("modelID"))
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            scope: b
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            per: b.get("per").and_then(Value::as_str).unwrap_or("").to_string(),
        })
        .collect()
}

