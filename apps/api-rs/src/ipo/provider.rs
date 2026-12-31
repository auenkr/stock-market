//! The replaceable part of the IPO feature.
//!
//! To change source, implement [`IpoProvider`] in a new module and construct
//! it in `main.rs`. Routes, validation, caching and JSON stay as they are.

use super::model::{Board, IpoDetail, IpoGmp, IpoList, IpoReview, IpoSubscription};
use crate::error::{upstream_error, DataError};
use std::{future::Future, pin::Pin, time::Duration};

pub type Fetch<'a, T> = Pin<Box<dyn Future<Output = Result<T, DataError>> + Send + 'a>>;

/// Inputs are already validated: `page` starts at 1 and `id` is a slug.
/// Return a 404 `NOT_FOUND` error for an unknown id, and `None` for data the
/// source does not have. Never estimate a missing value.
pub trait IpoProvider: Send + Sync {
    /// Cache namespace. Change it whenever parsing changes so documents cached
    /// by an earlier version or another provider are not reused.
    fn cache_id(&self) -> &'static str;
    fn list(&self, board: Board, page: u32) -> Fetch<'_, IpoList>;
    fn detail<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoDetail>;
    fn gmp<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoGmp>;
    fn subscription<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoSubscription>;
    fn review<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoReview>;
}

/// HTTP GET with retries, shared by providers.
pub struct HttpSource {
    client: reqwest::Client,
    base_url: String,
}

pub struct Page {
    /// Address after redirects.
    pub url: url::Url,
    pub body: String,
}

impl HttpSource {
    pub fn new(base_url: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("ipo-data-client/1.0")
            .build()
            .expect("reqwest client");
        Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    pub async fn get(&self, path: &str) -> Result<Page, DataError> {
        const ATTEMPTS: u32 = 3;
        let url = url::Url::parse(&format!("{}{path}", self.base_url))
            .map_err(|_| upstream_error(None))?;
        let mut last = upstream_error(None);
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt - 1))).await;
            }
            match self.client.get(url.clone()).send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    if status == 404 {
                        return Err(DataError::new("IPO not found", 404, "NOT_FOUND"));
                    }
                    if (200..300).contains(&status) {
                        let url = response.url().clone();
                        let body = response.text().await.map_err(|_| upstream_error(None))?;
                        return Ok(Page { url, body });
                    }
                    tracing::warn!(event = "api.ipo.upstream_status", path = %url.path(), status);
                    last = upstream_error(Some(status));
                    if status != 408 && status != 429 && status < 500 {
                        return Err(last);
                    }
                }
                Err(error) => {
                    tracing::warn!(event = "api.ipo.transport_error", path = %url.path(), error = %error);
                }
            }
        }
        Err(last)
    }
}
