use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::provider::{
    format_with_commas, request_with_retry, ApiError, ConnectionTestResult, TranslationProvider,
};

pub const FREE_BASE: &str = "https://api-free.deepl.com/v2";
pub const PRO_BASE: &str = "https://api.deepl.com/v2";
pub const MAX_TEXTS_PER_REQUEST: usize = 50;
pub const MAX_BYTES_PER_REQUEST: usize = 100 * 1024;

pub fn chunk_texts(texts: &[String]) -> Vec<Vec<String>> {
    let mut chunks = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut current_bytes = 0usize;

    for text in texts {
        let size = text.len();
        if !current.is_empty()
            && (current.len() >= MAX_TEXTS_PER_REQUEST || current_bytes + size > MAX_BYTES_PER_REQUEST)
        {
            chunks.push(std::mem::take(&mut current));
            current_bytes = 0;
        }
        current.push(text.clone());
        current_bytes += size;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

#[derive(Serialize)]
struct TranslateRequest<'a> {
    text: &'a [String],
    target_lang: &'static str,
}

#[derive(Deserialize)]
struct TranslateResponse {
    translations: Vec<TranslatedItem>,
}

#[derive(Deserialize)]
struct TranslatedItem {
    text: String,
}

#[derive(Deserialize)]
struct UsageResponse {
    #[serde(default)]
    character_count: i64,
    #[serde(default)]
    character_limit: i64,
}

pub struct DeepLProvider {
    pub api_key: String,
    pub timeout: Duration,
    pub base_url: String,
    pub retry_delay: Duration,
    client: reqwest::Client,
}

impl DeepLProvider {
    pub fn new(api_key: impl Into<String>, timeout_s: u64) -> Self {
        let api_key = api_key.into();
        let base_url = if api_key.ends_with(":fx") {
            FREE_BASE.to_string()
        } else {
            PRO_BASE.to_string()
        };
        let timeout = Duration::from_secs(timeout_s.max(1));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("valid reqwest client");
        Self {
            api_key,
            timeout,
            base_url,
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
        format!("DeepL-Auth-Key {}", self.api_key)
    }
}

#[async_trait]
impl TranslationProvider for DeepLProvider {
    async fn translate(&self, texts: &[String]) -> Result<Vec<String>, ApiError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut results = Vec::with_capacity(texts.len());
        let url = format!("{}/translate", self.base_url);
        let auth = self.auth_header();

        for chunk in chunk_texts(texts) {
            let body = TranslateRequest {
                text: &chunk,
                target_lang: "EN",
            };
            let resp = request_with_retry(
                || {
                    self.client
                        .post(&url)
                        .header("Authorization", &auth)
                        .json(&body)
                        .timeout(self.timeout)
                        .send()
                },
                2,
                self.retry_delay,
            )
            .await?;
            let parsed: TranslateResponse = resp.json().await?;
            results.extend(parsed.translations.into_iter().map(|t| t.text));
        }
        Ok(results)
    }

    async fn test_connection(&self) -> ConnectionTestResult {
        let url = format!("{}/usage", self.base_url);
        let auth = self.auth_header();
        let resp = request_with_retry(
            || {
                self.client
                    .get(&url)
                    .header("Authorization", &auth)
                    .timeout(self.timeout)
                    .send()
            },
            1,
            self.retry_delay,
        )
        .await;

        match resp {
            Ok(r) => match r.json::<UsageResponse>().await {
                Ok(usage) => {
                    let remaining = usage.character_limit - usage.character_count;
                    ConnectionTestResult {
                        ok: true,
                        message: "Connected".to_string(),
                        quota: Some(format!(
                            "{} / {} chars remaining",
                            format_with_commas(remaining),
                            format_with_commas(usage.character_limit),
                        )),
                    }
                }
                Err(e) => ConnectionTestResult {
                    ok: false,
                    message: e.to_string(),
                    quota: None,
                },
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
    async fn translate_batch_and_empty() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/translate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "translations": [{"text": "Hello"}, {"text": "World"}]
            })))
            .mount(&server)
            .await;

        let p = DeepLProvider::new("testkey:fx", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        assert!(p.translate(&[]).await.unwrap().is_empty());

        let res = p
            .translate(&["こんにちは".into(), "世界".into()])
            .await
            .unwrap();
        assert_eq!(res, vec!["Hello", "World"]);
    }

    #[tokio::test]
    async fn translate_chunks_over_50_texts() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/translate"))
            .respond_with(|req: &wiremock::Request| {
                let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
                let texts = body["text"].as_array().unwrap();
                assert!(texts.len() <= 50);
                let translations: Vec<_> = texts
                    .iter()
                    .map(|t| serde_json::json!({"text": format!("EN-{}", t.as_str().unwrap())}))
                    .collect();
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"translations": translations}))
            })
            .expect(3)
            .mount(&server)
            .await;

        let p = DeepLProvider::new("testkey:fx", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        let inputs: Vec<String> = (0..120).map(|i| format!("文{i}")).collect();
        let res = p.translate(&inputs).await.unwrap();
        assert_eq!(res.len(), 120);
        assert_eq!(res[0], "EN-文0");
        assert_eq!(res[119], "EN-文119");
    }

    #[tokio::test]
    async fn translate_retries_on_429() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/translate"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/translate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "translations": [{"text": "Recovered"}]
            })))
            .mount(&server)
            .await;

        let p = DeepLProvider::new("testkey:fx", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        let res = p.translate(&["テスト".into()]).await.unwrap();
        assert_eq!(res, vec!["Recovered"]);
    }

    #[test]
    fn free_and_pro_urls() {
        assert_eq!(DeepLProvider::new("mykey:fx", 30).base_url, FREE_BASE);
        assert_eq!(DeepLProvider::new("mykey-pro", 30).base_url, PRO_BASE);
    }

    #[tokio::test]
    async fn test_connection_ok_and_fail() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/usage"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "character_count": 12000,
                "character_limit": 500000
            })))
            .mount(&server)
            .await;

        let p = DeepLProvider::new("testkey:fx", 30)
            .with_base_url(server.uri())
            .with_retry_delay(Duration::ZERO);
        let ok = p.test_connection().await;
        assert!(ok.ok);
        assert!(ok.quota.unwrap().contains("488,000"));

        let fail_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/usage"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&fail_server)
            .await;
        let p_fail = DeepLProvider::new("bad:fx", 30)
            .with_base_url(fail_server.uri())
            .with_retry_delay(Duration::ZERO);
        let fail = p_fail.test_connection().await;
        assert!(!fail.ok);
        assert!(fail.message.contains("403"));
    }
}
