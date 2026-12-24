use anyhow::{Result, anyhow, bail};
use reqwest::Client;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::sleep;

use crate::control::stop_requested;

const BASE_URL: &str = "https://yx.dmzgame.com/warpath";

#[derive(Clone)]
pub struct ApiClient {
    client: Client,
    retries: u32,
    retry_delay: Duration,
    limit: Arc<Semaphore>,
}

impl ApiClient {
    pub fn new(max_concurrent: usize, retries: u32, retry_delay_secs: u64) -> Result<Self> {
        let insecure = std::env::var("WARPATH_SSL_VERIFY")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"))
            .unwrap_or(false);
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .danger_accept_invalid_certs(insecure)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36")
            .build()?;
        Ok(Self {
            client,
            retries,
            retry_delay: Duration::from_secs(retry_delay_secs.max(1)),
            limit: Arc::new(Semaphore::new(max_concurrent.max(1))),
        })
    }

    pub async fn get_json(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let _permit = self.limit.acquire().await?;
        let url = format!("{BASE_URL}/{}", path.trim_start_matches('/'));
        let mut last_err = anyhow!("请求失败");
        for attempt in 0..=self.retries {
            if stop_requested() {
                bail!("已停止");
            }
            match self.client.get(&url).query(params).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    if status.as_u16() == 429 {
                        last_err = anyhow!("请求过于频繁");
                    } else if !status.is_success() {
                        last_err = anyhow!("请求失败，状态码 {status}");
                    } else if let Ok(value) = serde_json::from_str::<Value>(&text) {
                        return Ok(value);
                    } else {
                        last_err = anyhow!("响应不是有效 JSON");
                    }
                }
                Err(err) => last_err = anyhow!("请求发生错误: {err}"),
            }
            if attempt < self.retries {
                let wait = self.retry_delay * (attempt + 1);
                crate::logln!("等待 {} 秒后重试 {path}", wait.as_secs());
                sleep(wait).await;
            }
        }
        Err(last_err)
    }

    pub async fn data_field(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let body = self.get_json(path, params).await?;
        if body.get("Code").and_then(Value::as_i64) != Some(0) {
            bail!(
                "API 返回错误: {}",
                body.get("Message").and_then(Value::as_str).unwrap_or("未知错误")
            );
        }
        Ok(body.get("Data").cloned().unwrap_or(Value::Null))
    }
}

pub fn json_i64(value: &Value) -> i64 {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v as i64)).unwrap_or(0),
        Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

pub fn json_f64(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn json_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(v) => v.to_string(),
        _ => String::new(),
    }
}

pub fn field_i64(row: &Value, key: &str) -> i64 {
    row.get(key).map(json_i64).unwrap_or(0)
}

pub fn field_str(row: &Value, key: &str) -> String {
    row.get(key).map(json_str).unwrap_or_default()
}
