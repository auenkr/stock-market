//! IPO data: validates requests, asks the configured provider, and caches the
//! resulting JSON in Valkey when configured, otherwise in a process-local TTL
//! map. Nothing here knows which website the data comes from.

pub mod ipoji;
pub mod model;
pub mod provider;

use crate::{
    cache::SourceCache,
    error::{decode_error, encode_error, DataError},
};
use model::Board;
use provider::{Fetch, IpoProvider};
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;

const LIST_TTL: i64 = 10 * 60;
const DETAIL_TTL: i64 = 30 * 60;
const LIVE_TTL: i64 = 5 * 60;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Detail,
    Gmp,
    Subscription,
    Review,
}

#[derive(Clone)]
pub struct Ipo {
    provider: Arc<dyn IpoProvider>,
    cache: Option<SourceCache>,
    local: Arc<Mutex<HashMap<String, (i64, Value)>>>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Ipo {
    pub fn new(provider: Arc<dyn IpoProvider>, cache: Option<SourceCache>) -> Self {
        Self {
            provider,
            cache,
            local: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn list(&self, kind: &str, page: u32) -> Result<Value, DataError> {
        let board = Board::parse(kind)
            .ok_or_else(|| DataError::new("type must be mainboard or sme", 400, "INVALID_QUERY"))?;
        let page = page.max(1);
        self.cached(&format!("list:{}:{page}", board.as_str()), LIST_TTL, || {
            self.provider.list(board, page)
        })
        .await
    }

    pub async fn page(&self, page: Page, id: &str) -> Result<Value, DataError> {
        if !valid_id(id) {
            return Err(DataError::new(
                "id must be an IPO slug such as oswal-cables-ipo",
                400,
                "INVALID_QUERY",
            ));
        }
        let provider = &self.provider;
        match page {
            Page::Detail => {
                self.cached(&format!("detail:{id}"), DETAIL_TTL, || provider.detail(id))
                    .await
            }
            Page::Gmp => {
                self.cached(&format!("gmp:{id}"), LIVE_TTL, || provider.gmp(id))
                    .await
            }
            Page::Subscription => {
                self.cached(&format!("subscription:{id}"), LIVE_TTL, || {
                    provider.subscription(id)
                })
                .await
            }
            Page::Review => {
                self.cached(&format!("review:{id}"), DETAIL_TTL, || provider.review(id))
                    .await
            }
        }
    }

    async fn cached<'a, T: Serialize>(
        &self,
        key: &str,
        ttl: i64,
        fetch: impl FnOnce() -> Fetch<'a, T>,
    ) -> Result<Value, DataError> {
        let key = format!("ipo:{}:{key}", self.provider.cache_id());
        let load = || async {
            let document = fetch().await?;
            serde_json::to_value(document).map_err(|_| {
                DataError::new(
                    "IPO data could not be encoded",
                    500,
                    "INTERNAL_SERVER_ERROR",
                )
            })
        };
        if let Some(cache) = &self.cache {
            let load = || async { load().await.map_err(|e| encode_error(&e)) };
            return cache
                .remember(&key, ttl, load, None)
                .await
                .map(|hit| hit.value)
                .map_err(|e| decode_error(&e));
        }
        let mut local = self.local.lock().await;
        if let Some((expires, value)) = local.get(&key) {
            if *expires > now_ms() {
                return Ok(value.clone());
            }
        }
        let value = load().await?;
        local.retain(|_, (expires, _)| *expires > now_ms());
        local.insert(key, (now_ms() + ttl * 1000, value.clone()));
        Ok(value)
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::{model::*, *};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A second provider: proves the service depends only on the trait.
    #[derive(Default)]
    struct Fake {
        hits: AtomicUsize,
    }

    impl Fake {
        fn reply<T: Send + 'static>(&self, id: &str, value: T) -> Fetch<'_, T> {
            self.hits.fetch_add(1, Ordering::SeqCst);
            let missing = id == "missing-ipo";
            Box::pin(async move {
                if missing {
                    Err(DataError::new("IPO not found", 404, "NOT_FOUND"))
                } else {
                    Ok(value)
                }
            })
        }
    }

    impl IpoProvider for Fake {
        fn cache_id(&self) -> &'static str {
            "fake"
        }
        fn list(&self, board: Board, page: u32) -> Fetch<'_, IpoList> {
            let item = IpoListItem {
                id: "acme-ipo".into(),
                name: "Acme".into(),
                section: ListSection::Current,
                status: Some(Status::Upcoming),
                exchanges: vec!["NSE".into()],
                open: india_midnight(chrono::NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()),
                close: None,
                listing_date: None,
                price_band: PriceBand {
                    low: Some(10.0),
                    high: Some(12.0),
                },
                lot_size: LotSize::default(),
                issue_size_crore: None,
                gmp: GmpQuote::default(),
                subscribed_times: None,
            };
            self.reply("", IpoList::new(board, page, true, vec![item]))
        }
        fn detail<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoDetail> {
            self.reply(
                id,
                IpoDetail {
                    id: id.into(),
                    ..Default::default()
                },
            )
        }
        fn gmp<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoGmp> {
            self.reply(
                id,
                IpoGmp {
                    id: id.into(),
                    ..Default::default()
                },
            )
        }
        fn subscription<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoSubscription> {
            self.reply(
                id,
                IpoSubscription {
                    id: id.into(),
                    ..Default::default()
                },
            )
        }
        fn review<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoReview> {
            self.reply(
                id,
                IpoReview {
                    id: id.into(),
                    ..Default::default()
                },
            )
        }
    }

    #[tokio::test]
    async fn any_provider_produces_the_fixed_json_contract() {
        let ipo = Ipo::new(Arc::new(Fake::default()), None);
        assert_eq!(
            ipo.list("mainboard", 1).await.unwrap(),
            json!({
                "type": "mainboard", "page": 1, "nextPage": 2, "count": 1,
                "items": [{
                    "id": "acme-ipo", "name": "Acme", "section": "current", "status": "upcoming", "exchanges": ["NSE"],
                    "open": "2026-10-26T00:00:00+05:30", "close": null, "listingDate": null,
                    "priceBand": { "low": 10.0, "high": 12.0 }, "lotSize": { "shares": null, "value": null },
                    "issueSizeCrore": null, "gmp": { "amount": null, "percent": null }, "subscribedTimes": null
                }]
            })
        );
        for (page, keys) in [
            (Page::Detail, "about anchors bankers documents documentsOverview faq financials id issueSummary kpis lotSize name news objects strengthsAndRisks timetable valuation"),
            (Page::Gmp, "chart company dayWise expectedListing faq id kostakAndSauda name reliability timetable today trend"),
            (Page::Subscription, "allotmentOdds anchors dayWise faq id insights liveBidding name readingTheData status timetable"),
            (Page::Review, "analystReviews detailedReview faq hero id latestReviews name summary verdict"),
        ] {
            let value = ipo.page(page, "acme-ipo").await.unwrap();
            let mut actual: Vec<_> = value.as_object().unwrap().keys().map(String::as_str).collect();
            actual.sort();
            assert_eq!(actual.join(" "), keys);
        }
    }

    #[tokio::test]
    async fn successes_are_cached_and_failures_are_not() {
        let fake = Arc::new(Fake::default());
        let ipo = Ipo::new(fake.clone(), None);
        let hits = || fake.hits.load(Ordering::SeqCst);
        assert_eq!(
            ipo.list("mainboard", 1).await.unwrap(),
            ipo.list("mainboard", 1).await.unwrap()
        );
        assert_eq!(hits(), 1);
        ipo.list("sme", 1).await.unwrap();
        ipo.list("mainboard", 2).await.unwrap();
        assert_eq!(hits(), 3, "type and page are separate cache entries");
        ipo.page(Page::Detail, "acme-ipo").await.unwrap();
        ipo.page(Page::Gmp, "acme-ipo").await.unwrap();
        assert_eq!(hits(), 5, "each page kind is a separate cache entry");
        for _ in 0..2 {
            let missing = ipo.page(Page::Detail, "missing-ipo").await.unwrap_err();
            assert_eq!((missing.status, missing.code.as_str()), (404, "NOT_FOUND"));
        }
        assert_eq!(hits(), 7);
    }

    #[tokio::test]
    async fn invalid_input_never_reaches_the_provider() {
        let fake = Arc::new(Fake::default());
        let ipo = Ipo::new(fake.clone(), None);
        assert_eq!(ipo.list("bonds", 1).await.unwrap_err().status, 400);
        for id in ["../x", "", "BAD"] {
            assert_eq!(ipo.page(Page::Detail, id).await.unwrap_err().status, 400);
        }
        assert_eq!(fake.hits.load(Ordering::SeqCst), 0);
    }
}
