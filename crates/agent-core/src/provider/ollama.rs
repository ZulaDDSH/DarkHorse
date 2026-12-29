use std::time::Duration;

use futures_util::StreamExt as _;
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PROBE_BYTES: usize = 4 * 1024 * 1024;

/// Context length an Ollama server serves `model` with; `None` for other servers.
pub(crate) async fn probe_context_window(
    http: &Client,
    base_url: &str,
    secret: &str,
    model: &str,
) -> Option<u64> {
    let loaded = fetch_json(http.get(format!("{base_url}/api/ps")), secret).await?;
    if let Some(window) = loaded_window(&loaded, model) {
        return Some(window);
    }
    let show = http
        .post(format!("{base_url}/api/show"))
        .json(&json!({ "model": model }));
    configured_window(&fetch_json(show, secret).await?)
}

async fn fetch_json(mut request: RequestBuilder, secret: &str) -> Option<Value> {
    if !secret.is_empty() {
        request = request.bearer_auth(secret);
    }
    let response = request.timeout(PROBE_TIMEOUT).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut chunks = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.ok()?;
        if body.len().saturating_add(chunk.len()) > MAX_PROBE_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).ok()
}

/// `/api/ps` reports the window of models that are already loaded.
fn loaded_window(body: &Value, model: &str) -> Option<u64> {
    let tagged = (!model.contains(':')).then(|| format!("{model}:latest"));
    let is_model = |name: &str| name == model || tagged.as_deref() == Some(name);
    body.get("models")?
        .as_array()?
        .iter()
        .find(|entry| {
            ["name", "model"]
                .into_iter()
                .filter_map(|key| entry.get(key).and_then(Value::as_str))
                .any(is_model)
        })?
        .get("context_length")?
        .as_u64()
        .filter(|window| *window > 0)
}

/// `/api/show` for a model that is not loaded yet. Its `model_info` context
/// length is the model's maximum, not what the server allocates, so it is unused.
fn configured_window(body: &Value) -> Option<u64> {
    body.get("serving_context_length")
        .and_then(Value::as_u64)
        .filter(|window| *window > 0)
        .or_else(|| {
            body.get("parameters")?.as_str()?.lines().find_map(|line| {
                let mut words = line.split_whitespace();
                match (words.next(), words.next()) {
                    (Some("num_ctx"), Some(value)) => value.parse::<u64>().ok(),
                    _ => None,
                }
            })
        })
        .filter(|window| *window > 0)
}
