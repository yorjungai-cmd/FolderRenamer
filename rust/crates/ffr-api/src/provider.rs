use std::future::Future;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const RETRYABLE_STATUS_CODES: &[u16] = &[429, 500, 502, 503, 504];

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("HTTP {status}")]
    HttpStatus { status: u16, message: String },
    #[error("Request error: {0}")]
    Request(#[from] reqwest::Error),
    #[error("Response parse error: {0}")]
    Parse(String),
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub message: String,
    pub quota: Option<String>,
}

#[async_trait]
pub trait TranslationProvider: Send + Sync {
    async fn translate(&self, texts: &[String]) -> Result<Vec<String>, ApiError>;
    async fn test_connection(&self) -> ConnectionTestResult;
}

pub fn parse_retry_after(header_value: Option<&str>, default_delay: Duration) -> Duration {
    let max_delay = Duration::from_secs(10);
    let Some(raw) = header_value else {
        return default_delay.min(max_delay);
    };
    match raw.trim().parse::<f64>() {
        Ok(secs) if secs.is_finite() => {
            Duration::from_secs_f64(secs.clamp(0.0, 10.0))
        }
        _ => default_delay.min(max_delay),
    }
}

pub async fn request_with_retry<F, Fut>(
    mut make_req: F,
    max_retries: usize,
    base_delay: Duration,
) -> Result<reqwest::Response, ApiError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    let mut attempt = 0;
    loop {
        match make_req().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if RETRYABLE_STATUS_CODES.contains(&status) && attempt < max_retries {
                    let retry_after = resp
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok());
                    let backoff = base_delay.saturating_mul(1u32 << attempt.min(10));
                    let delay = parse_retry_after(retry_after, backoff);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    attempt += 1;
                    continue;
                }
                if status >= 400 {
                    return Err(ApiError::HttpStatus {
                        status,
                        message: format!("HTTP {status}"),
                    });
                }
                return Ok(resp);
            }
            Err(err) => {
                if (err.is_timeout() || err.is_connect()) && attempt < max_retries {
                    let delay = base_delay
                        .saturating_mul(1u32 << attempt.min(10))
                        .min(Duration::from_secs(10));
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    attempt += 1;
                    continue;
                }
                return Err(ApiError::Request(err));
            }
        }
    }
}

pub(crate) fn format_with_commas(n: i64) -> String {
    let negative = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if negative {
        out.push('-');
    }
    out.chars().rev().collect()
}

pub(crate) fn format_usd(amount: f64) -> String {
    let cents = (amount * 100.0).round() as i64;
    let whole = cents / 100;
    let frac = (cents % 100).abs();
    format!("${}.{:02}", format_with_commas(whole), frac)
}
