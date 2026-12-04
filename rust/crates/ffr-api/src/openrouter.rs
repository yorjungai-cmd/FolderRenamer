use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use async_trait::async_trait;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::provider::{
    format_usd, request_with_retry, ApiError, ConnectionTestResult, TranslationProvider,
};

pub const BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const SYSTEM_PROMPT: &str = "You are a filename translator. Translate each Chinese, Japanese, or Korean text segment to natural, concise English. Preserve numbers, spacing, and structure. Return ONLY a JSON array of translated strings in the exact same order and length as the input, with no markdown fences or commentary.";

fn numbered_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(\d+)[.)：:]\s*(.*)$").expect("valid numbered line regex"))
}

fn code_fence_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?is)^\s*```(?:json)?\s*(.*?)\s*```\s*$").expect("valid code fence regex")
    })
}

pub fn parse_llm_translations(content: Option<&str>, originals: &[String]) -> Vec<String> {
    let expected = originals.len();
    if expected == 0 {
        return Vec::new();
    }
    let mut raw = content.unwrap_or("").trim().to_string();
    if raw.is_empty() {
        return originals.to_vec();
    }

    if let Some(caps) = code_fence_re().captures(&raw) {
        if let Some(inner) = caps.get(1) {
            raw = inner.as_str().trim().to_string();
        }
    }

    // 1. Preferred: exact JSON array of strings/numbers.
    if raw.starts_with('[') {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) {
            if arr
                .iter()
                .all(|v| matches!(v, Value::String(_) | Value::Number(_)))
            {
                let mut items: Vec<String> = arr
                    .iter()
                    .take(expected)
                    .enumerate()
                    .map(|(i, item)| {
                        let s = match item {
                            Value::String(text) => text.trim().to_string(),
                            Value::Number(num) => num.to_string(),
                            _ => String::new(),
                        };
                        if s.is_empty() {
                            originals[i].clone()
                        } else {
                            s
                        }
                    })
                    .collect();
                while items.len() < expected {
                    items.push(originals[items.len()].clone());
                }
                return items;
            }
        }
    }

    // 2. Fallback: numbered lines ("1. 100 Days of Summer") mapped by explicit index.
    let non_empty: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut indexed: HashMap<usize, String> = HashMap::new();
    for line in &non_empty {
        if let Some(caps) = numbered_line_re().captures(line) {
            if let Ok(num) = caps[1].parse::<usize>() {
                if num >= 1 && num <= expected {
                    let idx = num - 1;
                    let text = caps[2].trim();
                    if !text.is_empty() {
                        indexed.entry(idx).or_insert_with(|| text.to_string());
                    }
                }
            }
        }
    }
    if !indexed.is_empty() {
        return (0..expected)
            .map(|i| indexed.get(&i).cloned().unwrap_or_else(|| originals[i].clone()))
            .collect();
    }

    // 3. Fallback: plain unnumbered lines in order.
    let mut results: Vec<String> = non_empty
        .iter()
        .take(expected)
        .map(|s| (*s).to_string())
        .collect();
    while results.len() < expected {
        results.push(originals[results.len()].clone());
    }
    results
}

#[derive(Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    #[serde(default)]
    message: ChatMessage,
}

#[derive(Default, Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

#[derive(Deserialize)]
struct AuthKeyResponse {
    #[serde(default)]
    data: Option<AuthKeyData>,
}

#[derive(Deserialize)]
struct AuthKeyData {
    limit_remaining: Option<f64>,
}

pub struct OpenRouterProvider {
    pub api_key: String,
    pub model: String,
    pub timeout: Duration,
    pub base_url: String,
    pub retry_delay: Duration,
    client: reqwest::Client,
}

impl OpenRouterProvider {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, timeout_s: u64) -> Self {
        let timeout = Duration::from_secs(timeout_s.max(1));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("valid reqwest client");
        Self {
            api_key: api_key.into(),
            model: model.into(),
            timeout,
            base_url: BASE_URL.to_string(),
            retry_delay: Duration::from_millis(500),
            client,
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.api_key)
    }

    pub async fn list_models(&self) -> Result<Vec<String>, ApiError> {
        let url = format!("{}/models", self.base_url);
        let auth = self.auth_header();
        let resp = request_with_retry(
            || {
                self.client
                    .get(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .timeout(self.timeout)
                    .send()
            },
            1,
            self.retry_delay,
        )
        .await?;
        let parsed: ModelsResponse = resp.json().await?;
        let mut ids: Vec<String> = parsed.data.into_iter().map(|m| m.id).collect();
        ids.sort();
        Ok(ids)
    }
}

#[async_trait]
impl TranslationProvider for OpenRouterProvider {
    async fn translate(&self, texts: &[String]) -> Result<Vec<String>, ApiError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/chat/completions", self.base_url);
        let auth = self.auth_header();
        let payload_text = serde_json::to_string(texts)
            .map_err(|e| ApiError::Parse(e.to_string()))?;
        let body = serde_json::json!({
            "model": self.model,
            "messages": [
                {"role": "system", "content": SYSTEM_PROMPT},
                {"role": "user", "content": payload_text},
            ],
        });

        let resp = request_with_retry(
            || {
                self.client
                    .post(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .json(&body)
                    .timeout(self.timeout)
                    .send()
            },
            2,
            self.retry_delay,
        )
        .await?;
        let parsed: ChatResponse = resp.json().await?;
        let content = parsed
            .choices
            .first()
            .and_then(|c| c.message.content.as_deref());
        Ok(parse_llm_translations(content, texts))
    }

    async fn test_connection(&self) -> ConnectionTestResult {
        let url = format!("{}/auth/key", self.base_url);
        let auth = self.auth_header();
        let auth_resp = request_with_retry(
            || {
                self.client
                    .get(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .timeout(self.timeout)
                    .send()
            },
            1,
            self.retry_delay,
        )
        .await;

        let resp = match auth_resp {
            Ok(r) => r,
            Err(ApiError::HttpStatus { status, .. }) => {
                return ConnectionTestResult {
                    ok: false,
                    message: format!("HTTP {status}"),
                    quota: None,
                }
            }
            Err(e) => {
                return ConnectionTestResult {
                    ok: false,
                    message: e.to_string(),
                    quota: None,
                }
            }
        };

        let quota = match resp.json::<AuthKeyResponse>().await {
            Ok(parsed) => parsed
                .data
                .and_then(|d| d.limit_remaining)
                .map(|rem| format!("{} remaining", format_usd(rem))),
            Err(_) => None,
        };

        match self.list_models().await {
            Ok(models) => ConnectionTestResult {
                ok: true,
                message: format!("Connected — {} models available", models.len()),
                quota,
            },
            Err(ApiError::HttpStatus { status, .. }) => ConnectionTestResult {
                ok: false,
                message: format!("HTTP {status}"),
                quota: None,
            },
            Err(e) => ConnectionTestResult {
                ok: false,
                message: e.to_string(),
                quota: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn translate_json_numbered_null_and_padding() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{"message": {"content": r#"["100 Days of Summer", "2nd Story"]"#}}]
            })))
            .mount(&server)
            .await;

        let p = OpenRouterProvider::new("key", "google/gemini-2.5-flash", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        let res = p.translate(&["百日".into(), "二話".into()]).await.unwrap();
        assert_eq!(res, vec!["100 Days of Summer", "2nd Story"]);

        // Numbered lines with preamble
        let numbered = parse_llm_translations(
            Some("Here are the translations:\n1. 100 Days of Summer\n2. 2nd Story"),
            &["田中美久".into(), "初めての撮影".into()],
        );
        assert_eq!(numbered, vec!["100 Days of Summer", "2nd Story"]);

        // Null content fallback
        assert_eq!(
            parse_llm_translations(None, &["orig1".into(), "orig2".into()]),
            vec!["orig1", "orig2"]
        );

        // Short response padded with originals
        assert_eq!(
            parse_llm_translations(Some("1. Only One"), &["text1".into(), "text2".into()]),
            vec!["Only One", "text2"]
        );
    }

    #[tokio::test]
    async fn list_models_and_test_connection() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/auth/key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": {"limit_remaining": 12.5}
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{"id": "openai/gpt-4o"}, {"id": "anthropic/claude-3"}]
            })))
            .mount(&server)
            .await;

        let p = OpenRouterProvider::new("key", "model", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        let models = p.list_models().await.unwrap();
        assert_eq!(models, vec!["anthropic/claude-3", "openai/gpt-4o"]);

        let ok = p.test_connection().await;
        assert!(ok.ok);
        assert!(ok.message.contains("2 models"));
        assert!(ok.quota.unwrap().contains("$12.50"));

        let bad_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/auth/key"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&bad_server)
            .await;
        let p_bad = OpenRouterProvider::new("bad", "model", 30)
            .with_base_url(bad_server.uri())
            .with_retry_delay(Duration::ZERO);
        let fail = p_bad.test_connection().await;
        assert!(!fail.ok);
        assert!(fail.message.contains("401"));
    }
}
