//! IPO Ji (ipoji.com) provider. Its robots.txt allows crawlers on public pages.
//! It publishes no grey market premium or analyst reviews, so those are null.

use super::{
    model::*,
    provider::{Fetch, HttpSource, IpoProvider, Page},
    valid_id,
};
use crate::error::{upstream_error, DataError};
use chrono::{Datelike, NaiveDate, NaiveTime};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const CALENDAR_TTL: Duration = Duration::from_secs(30 * 60);

pub struct IpoJi {
    http: HttpSource,
    /// Year -> (loaded at, rows by id). The page is large and shared by every listing.
    calendars: Mutex<HashMap<i32, (Instant, Arc<Calendar>)>>,
}

type Calendar = HashMap<String, CalendarRow>;

/// Values the listing cards omit.
#[derive(Clone, Debug, PartialEq)]
struct CalendarRow {
    exchanges: Vec<String>,
    listing_date: Option<NaiveDate>,
    lot_shares: Option<f64>,
}

impl IpoJi {
    pub fn new(base_url: &str) -> Self {
        Self {
            http: HttpSource::new(base_url),
            calendars: Mutex::new(HashMap::new()),
        }
    }

    /// Listing page `page` (one-based). The site numbers pages from zero and
    /// redirects past-the-end pages to the first one; those come back as None.
    async fn list_page(
        &self,
        prefix: &str,
        name: &str,
        page: u32,
    ) -> Result<Option<Page>, DataError> {
        let query = if page > 1 {
            format!("?page={}", page - 1)
        } else {
            String::new()
        };
        let response = self.http.get(&format!("/{prefix}/{name}{query}")).await?;
        Ok(
            (page == 1 || response.url.query().is_some_and(|q| q.contains("page=")))
                .then_some(response),
        )
    }

    async fn calendar(&self, year: i32) -> Result<Arc<Calendar>, DataError> {
        let mut calendars = self.calendars.lock().await;
        if let Some((loaded, calendar)) = calendars.get(&year) {
            if loaded.elapsed() < CALENDAR_TTL {
                return Ok(calendar.clone());
            }
        }
        let page = self.http.get(&format!("/ipo-list?year={year}")).await?;
        let calendar = Arc::new(parse_calendar(&page.body));
        calendars.insert(year, (Instant::now(), calendar.clone()));
        Ok(calendar)
    }

    async fn load_list(&self, board: Board, page: u32) -> Result<IpoList, DataError> {
        let prefix = match board {
            Board::Mainboard => "ipo",
            Board::Sme => "sme-ipo",
        };
        let current = async {
            if page == 1 {
                self.list_page(prefix, "current-ipo", 1).await
            } else {
                Ok(None)
            }
        };
        let (current, upcoming, listed) = tokio::try_join!(
            current,
            self.list_page(prefix, "upcoming-ipo", page),
            self.list_page(prefix, "listed-ipo", page),
        )?;
        let today = chrono::Utc::now()
            .with_timezone(&chrono::FixedOffset::east_opt(19800).expect("India offset"))
            .date_naive();
        let listed_section = if page == 1 {
            ListSection::Recent
        } else {
            ListSection::Past
        };
        let mut items: Vec<IpoListItem> = Vec::new();
        let mut seen = HashSet::new();
        let mut has_next = false;
        for (source, section) in [
            (current, ListSection::Current),
            (upcoming, ListSection::Current),
            (listed, listed_section),
        ] {
            let Some(source) = source else { continue };
            let (cards, next) = parse_cards(&source.body, section, today);
            // Listed IPOs always exist, so none means the page layout changed.
            if section == ListSection::Recent && cards.is_empty() {
                return Err(unreadable("listed IPOs"));
            }
            has_next |= next;
            items.extend(
                cards
                    .into_iter()
                    .filter(|item| seen.insert(item.id.clone())),
            );
        }
        let years: BTreeSet<i32> = items
            .iter()
            .filter_map(|item| item.open.map(|d| d.year()))
            .collect();
        for year in years {
            match self.calendar(year).await {
                Ok(calendar) => items.iter_mut().for_each(|item| {
                    if let Some(row) = calendar.get(&item.id) {
                        enrich(item, row)
                    }
                }),
                // The cards are still useful without the extra columns.
                Err(error) => {
                    tracing::warn!(event = "api.ipo.calendar_unavailable", year, error = %error.message)
                }
            }
        }
        Ok(IpoList::new(board, page, has_next, items))
    }
}

impl IpoProvider for IpoJi {
    fn cache_id(&self) -> &'static str {
        "ipoji-v1"
    }

    fn list(&self, board: Board, page: u32) -> Fetch<'_, IpoList> {
        Box::pin(self.load_list(board, page))
    }

    fn detail<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoDetail> {
        Box::pin(async move { parse_detail(&self.http.get(&format!("/ipo/{id}")).await?.body, id) })
    }

    fn gmp<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoGmp> {
        Box::pin(async move {
            let detail = self.detail(id).await?;
            let expected_listing = ExpectedListing {
                issue_price: detail.issue_summary.and_then(|s| s.price_band.high),
                listing_date: detail.timetable.as_ref().and_then(|t| t.listing_date),
                ..Default::default()
            };
            Ok(IpoGmp {
                id: detail.id,
                name: detail.name,
                timetable: detail.timetable,
                expected_listing: Some(expected_listing),
                company: detail.about,
                ..Default::default()
            })
        })
    }

    fn subscription<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoSubscription> {
        Box::pin(async move {
            let path = format!("/ipo-subscription/{id}");
            let (detail, page) = tokio::try_join!(self.detail(id), self.http.get(&path))?;
            let mut subscription = parse_subscription(&page.body, id);
            subscription.name = detail.name;
            subscription.timetable = detail.timetable;
            Ok(subscription)
        })
    }

    fn review<'a>(&'a self, id: &'a str) -> Fetch<'a, IpoReview> {
        Box::pin(async move {
            let detail = self.detail(id).await?;
            Ok(IpoReview {
                id: detail.id,
                name: detail.name,
                ..Default::default()
            })
        })
    }
}

fn unreadable(what: &str) -> DataError {
    tracing::warn!(event = "api.ipo.layout_changed", what);
    DataError::new(
        "The data source returned an unexpected page",
        502,
        upstream_error(None).code,
    )
}

// --- text helpers ---------------------------------------------------------

fn sel(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text(el: ElementRef) -> String {
    squash(&el.text().collect::<Vec<_>>().join(" "))
}

fn first<'a>(el: ElementRef<'a>, css: &str) -> Option<ElementRef<'a>> {
    el.select(&sel(css)).next()
}

/// Unsigned numbers, ignoring thousands separators: "₹1,585-1,665" -> [1585, 1665].
fn numbers(s: &str) -> Vec<f64> {
    s.replace(',', "")
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|part| part.trim_matches('.').parse().ok())
        .collect()
}

/// A single cell such as "₹14,946", "-251.86", "21.05%" or "1.46 x".
fn number(s: &str) -> Option<f64> {
    let value = numbers(s).first().copied()?;
    Some(
        if s.trim_start_matches(['₹', ' ']).starts_with(['-', '−']) {
            -value
        } else {
            value
        },
    )
}

/// An amount in crores. A figure mixed with share counts is not a total.
fn crores(s: &str) -> Option<f64> {
    let lower = s.to_lowercase();
    if lower.contains("share") || !lower.contains("cr") {
        None
    } else {
        number(s)
    }
}

fn price_band(s: &str) -> PriceBand {
    let values = numbers(s);
    PriceBand {
        low: values.first().copied(),
        high: values.last().copied(),
    }
}

fn date(s: &str) -> Option<NaiveDate> {
    ["%d %b %Y", "%b %d, %Y", "%Y-%m-%d", "%d-%b-%y"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(s.trim(), f).ok())
}

fn midnight(s: &str) -> Option<Timestamp> {
    date(s).and_then(india_midnight)
}

fn known(s: String) -> Option<String> {
    (!["", "-", "–", "—", "N/A", "NA", "TBA", "To be announced"].contains(&s.as_str())).then_some(s)
}

fn exchanges(s: &str) -> Vec<String> {
    ["BSE", "NSE"]
        .into_iter()
        .filter(|e| {
            s.split(|c: char| !c.is_alphanumeric())
                .any(|word| word == *e)
        })
        .map(String::from)
        .collect()
}

fn short_name(s: &str) -> String {
    s.trim_end_matches(" IPO").to_string()
}

fn section(description: Option<String>, items: Vec<String>) -> Option<TextSection> {
    let description = description.filter(|d| !d.is_empty());
    (description.is_some() || !items.is_empty()).then_some(TextSection { description, items })
}

fn texts(root: ElementRef, css: &str) -> Vec<String> {
    root.select(&sel(css))
        .map(text)
        .filter(|t| !t.is_empty())
        .collect()
}

fn rows(table: ElementRef) -> Vec<Vec<String>> {
    table
        .select(&sel("tr"))
        .map(|row| {
            row.children()
                .filter_map(ElementRef::wrap)
                .filter(|c| matches!(c.value().name(), "td" | "th"))
                .map(text)
                .collect()
        })
        .collect()
}

fn cell(row: &[String], index: usize) -> &str {
    row.get(index).map(String::as_str).unwrap_or("")
}

// --- listings -------------------------------------------------------------

fn parse_cards(html: &str, section: ListSection, today: NaiveDate) -> (Vec<IpoListItem>, bool) {
    let doc = Html::parse_document(html);
    let has_next = doc.select(&sel("a[rel='next']")).next().is_some();
    let (time, stat) = (sel(".ipo-card-date time"), sel(".ipo-card-body-stat"));
    let article = sel("article.ipo-card[data-agent-href]");
    let items = doc.select(&article).filter_map(|card| {
        let id = card
            .value()
            .attr("data-agent-href")?
            .rsplit('/')
            .next()?
            .to_string();
        if !valid_id(&id) {
            return None;
        }
        // Unannounced dates carry a placeholder datetime, so read the label.
        let mut dates = card.select(&time).map(|t| date(&text(t)));
        let (open, close) = (dates.next().flatten(), dates.next().flatten());
        let badge = first(card, ".ipo-card-status-badge")
            .map(text)
            .unwrap_or_default()
            .to_lowercase();
        let status = if section != ListSection::Current {
            Status::Listed
        } else if badge.contains("allot")
            || badge.contains("closed")
            || close.is_some_and(|d| d < today)
        {
            Status::Closed
        } else if open.is_some_and(|d| d <= today) {
            Status::Open
        } else {
            Status::Upcoming
        };
        let mut stats = HashMap::new();
        for s in card.select(&stat) {
            if let (Some(label), Some(value)) = (
                first(s, ".ipo-card-secondary-label"),
                first(s, ".ipo-card-body-value"),
            ) {
                stats.insert(text(label).to_lowercase(), text(value));
            }
        }
        let value = |label: &str| stats.get(label).map(String::as_str).unwrap_or("");
        let tickers = texts(card, ".ipo-card-market-badge, .ipo-card-footer-text").join(" ");
        let mut item = IpoListItem {
            id,
            name: short_name(&text(first(card, ".ipo-card-name")?)),
            section,
            status: Some(status),
            exchanges: exchanges(&tickers),
            open: open.and_then(india_midnight),
            close: close.and_then(india_midnight),
            listing_date: None,
            price_band: price_band(value("offer price")),
            lot_size: LotSize::default(),
            issue_size_crore: crores(value("issue size")),
            gmp: GmpQuote::default(),
            subscribed_times: number(value("subscription")),
        };
        set_lot(&mut item, number(value("lot size")));
        Some(item)
    });
    (items.collect(), has_next)
}

/// One lot at the upper price.
fn set_lot(item: &mut IpoListItem, shares: Option<f64>) {
    item.lot_size = LotSize {
        shares,
        value: shares
            .zip(item.price_band.high)
            .map(|(shares, price)| shares * price),
    };
}

fn parse_calendar(html: &str) -> Calendar {
    let doc = Html::parse_document(html);
    let (link, badge, td) = (
        sel("a[href^='/ipo/']"),
        sel(".company-badges .badge"),
        sel("td"),
    );
    doc.select(&sel("tr.ipo-row"))
        .filter_map(|row| {
            let id = row
                .select(&link)
                .next()?
                .value()
                .attr("href")?
                .rsplit('/')
                .next()?
                .to_string();
            let cells: Vec<String> = row.select(&td).map(text).collect();
            let badges = row.select(&badge).map(text).collect::<Vec<_>>().join(" ");
            Some((
                id,
                CalendarRow {
                    exchanges: exchanges(&badges),
                    listing_date: date(cell(&cells, 3)),
                    lot_shares: number(cell(&cells, 5)),
                },
            ))
        })
        .collect()
}

fn enrich(item: &mut IpoListItem, row: &CalendarRow) {
    if !row.exchanges.is_empty() {
        item.exchanges = row.exchanges.clone();
    }
    item.listing_date = row.listing_date.and_then(india_midnight);
    if item.lot_size.shares.is_none() {
        set_lot(item, row.lot_shares);
    }
}

// --- detail ---------------------------------------------------------------

fn parse_detail(html: &str, id: &str) -> Result<IpoDetail, DataError> {
    let doc = Html::parse_document(html);
    let root = doc.root_element();
    let name = first(root, "#ipo-page-heading")
        .map(text)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| unreadable("IPO detail"))?;

    let mut facts: HashMap<String, String> = HashMap::new();
    // The details list comes last because it is the more precise of the two.
    for pair in root.select(&sel(".fact-item, .detail-list__row")) {
        if let (Some(label), Some(value)) = (first(pair, "dt"), first(pair, "dd")) {
            if let Some(value) = known(text(value)) {
                facts.insert(text(label).to_lowercase(), value);
            }
        }
    }
    let fact = |label: &str| facts.get(label).map(String::as_str).unwrap_or("");
    let has_shares = |label: &str| !numbers(fact(label)).is_empty();

    let mut timetable = Timetable::default();
    for step in root.select(&sel(".ipo-timeline .step")) {
        let value = first(step, ".step-date")
            .map(text)
            .and_then(|d| midnight(&d));
        match first(step, ".step-label")
            .map(text)
            .unwrap_or_default()
            .as_str()
        {
            "Open Date" => timetable.open_date = value,
            "Close Date" => timetable.close_date = value,
            "Allotment Date" => timetable.allotment_date = value,
            "Listing Date" => timetable.listing_date = value,
            _ => {}
        }
    }

    let issue_summary = IssueSummary {
        price_band: price_band(fact("issue price")),
        face_value: number(fact("face value")),
        lot_size_shares: number(fact("lot size")),
        issue_size_crore: crores(fact("issue size")),
        sale_type: match (
            has_shares("fresh issue"),
            has_shares("offer for sale (ofs)"),
        ) {
            (true, true) => Some("Fresh issue and offer for sale".into()),
            (true, false) => Some("Fresh issue".into()),
            (false, true) => Some("Offer for sale".into()),
            (false, false) => None,
        },
        exchanges: exchanges(fact("listing at")),
        registrar: facts.get("registrar").cloned(),
        minimum_investment: number(fact("minimum investment")),
    };

    let lot_size = first(root, "#market-lot-size table").map(|table| {
        rows(table)
            .iter()
            .skip(1)
            .map(|r| LotCategory {
                category: cell(r, 0).into(),
                lots: number(cell(r, 1)),
                shares: number(cell(r, 2)),
                amount: number(cell(r, 3)),
            })
            .collect()
    });

    let (strengths, risks) = (texts(root, ".strength-item"), texts(root, ".weakness-item"));
    let strengths_and_risks = (!strengths.is_empty() || !risks.is_empty())
        .then_some(StrengthsAndRisks { strengths, risks });

    let mut metrics: HashMap<String, f64> = HashMap::new();
    for pair in root.select(&sel("#valuations .v-pair")) {
        if let (Some(label), Some(value)) = (
            first(pair, ".v-dt"),
            first(pair, ".v-dd").map(text).and_then(|v| number(&v)),
        ) {
            metrics.insert(text(label), value);
        }
    }
    let metric = |label: &str| metrics.get(label).copied();
    let kpis = Kpis {
        eps: IssueComparison {
            pre_issue: metric("EPS Pre IPO"),
            post_issue: metric("EPS Post IPO"),
        },
        pe_ratio: IssueComparison {
            pre_issue: metric("P/E Pre IPO"),
            post_issue: metric("P/E Post IPO"),
        },
        market_cap_crore: IssueComparison {
            pre_issue: None,
            post_issue: metric("Market Cap"),
        },
    };
    let valuation = Valuation {
        eps: kpis.eps.post_issue,
        pe: kpis.pe_ratio.post_issue,
        roe: metric("ROE"),
        roce: metric("ROCE"),
        ronw: metric("RoNW"),
        nav: None,
    };

    let bankers = first(root, ".lm-body")
        .map(text)
        .and_then(known)
        .map(|names| names.split(", ").map(|n| n.trim().to_string()).collect())
        .unwrap_or_default();

    Ok(IpoDetail {
        id: id.into(),
        name: Some(name),
        timetable: Some(timetable),
        issue_summary: Some(issue_summary),
        lot_size,
        strengths_and_risks,
        financials: first(root, "#financials table").map(|table| financials(&rows(table))),
        kpis: (kpis != Kpis::default()).then_some(kpis),
        valuation: (valuation != Valuation::default()).then_some(valuation),
        objects: section(None, texts(root, "dd[id^='issue-objective-']")),
        about: section(first(root, "#aboutCompany").map(text), vec![]),
        documents: section(None, texts(root, "#documents .document-info")),
        bankers: section(None, bankers),
        faq: faq(&doc),
        ..Default::default()
    })
}

fn financials(rows: &[Vec<String>]) -> Vec<FinancialPeriod> {
    let Some(headers) = rows.first() else {
        return vec![];
    };
    (1..headers.len())
        .map(|column| {
            let value = |label: &str| {
                rows.iter()
                    .find(|r| cell(r, 0) == label)
                    .and_then(|r| number(cell(r, column)))
            };
            FinancialPeriod {
                date: midnight(&headers[column]),
                revenue_from_operations_crore: value("Revenue"),
                total_income_crore: None,
                profit_after_tax_crore: value("Profit After Tax"),
                net_worth_crore: value("Net Worth"),
                total_borrowing_crore: value("Total Borrowing"),
                total_assets_crore: value("Assets"),
            }
        })
        .collect()
}

fn faq(doc: &Html) -> Vec<Faq> {
    doc.select(&sel("script[type='application/ld+json']"))
        .filter_map(|s| serde_json::from_str::<Value>(&s.text().collect::<String>()).ok())
        .filter(|block| block["@type"] == "FAQPage")
        .flat_map(|block| block["mainEntity"].as_array().cloned().unwrap_or_default())
        .filter_map(|q| {
            Some(Faq {
                question: q["name"].as_str()?.into(),
                answer: q["acceptedAnswer"]["text"].as_str()?.into(),
            })
        })
        .collect()
}

// --- subscription ---------------------------------------------------------

/// The table that shares a container with the given heading.
fn table_under<'a>(root: ElementRef<'a>, heading: &str) -> Option<ElementRef<'a>> {
    first(root, heading)?
        .parent()
        .and_then(ElementRef::wrap)
        .and_then(|container| first(container, "table"))
}

fn parse_subscription(html: &str, id: &str) -> IpoSubscription {
    let doc = Html::parse_document(html);
    let root = doc.root_element();

    let demand: HashMap<String, Option<f64>> = table_under(root, "#subscription-crores-heading")
        .map(|t| {
            rows(t)
                .into_iter()
                .map(|r| (cell(&r, 0).to_lowercase(), number(cell(&r, 2))))
                .collect()
        })
        .unwrap_or_default();
    let live_bidding: Vec<BiddingCategory> = table_under(root, "#subscription-shares-heading")
        .map(|t| {
            rows(t)
                .iter()
                .skip(1)
                .filter(|r| r.len() == 4)
                .map(|r| BiddingCategory {
                    category: cell(r, 0).into(),
                    offered_shares: number(cell(r, 1)),
                    applied_shares: number(cell(r, 2)),
                    amount_crore: demand.get(&cell(r, 0).to_lowercase()).copied().flatten(),
                    subscription_times: number(cell(r, 3)),
                })
                .collect()
        })
        .unwrap_or_default();

    let records: Vec<SubscriptionDay> = root
        .select(&sel("#day-wise-subscription tbody tr"))
        .filter_map(|row| {
            let day = first(row, ".daywise-date")
                .map(text)
                .and_then(|d| date(&d))?;
            let time = first(row, ".daywise-time")
                .map(text)
                .and_then(|t| NaiveTime::parse_from_str(&t, "%I:%M %p").ok())
                .unwrap_or(NaiveTime::MIN);
            let cells: Vec<String> = row.select(&sel("td")).map(text).collect();
            // One cell holds total NII, then bNII and sNII when split.
            let nii: Vec<Option<f64>> = cell(&cells, 2).split_whitespace().map(number).collect();
            let nii = |index: usize| nii.get(index).copied().flatten();
            Some(SubscriptionDay {
                date: india_time(day, time),
                qib: number(cell(&cells, 1)),
                nii: nii(0),
                bnii: nii(1),
                snii: nii(2),
                retail: number(cell(&cells, 3)),
                total: number(cell(&cells, 4)),
            })
        })
        .collect();

    let insights = root
        .select(&sel("section.subscription-container"))
        .find(|s| {
            first(*s, "h2")
                .map(text)
                .is_some_and(|t| t.starts_with("What this means"))
        })
        .map(|s| texts(s, "p:not([class])").join("\n\n"));

    IpoSubscription {
        id: id.into(),
        status: section(first(root, ".subs-answer").map(text), vec![]),
        live_bidding: (!live_bidding.is_empty()).then_some(live_bidding),
        allotment_odds: section(first(root, ".subs-allotment-line").map(text), vec![]),
        insights: section(insights, vec![]),
        day_wise: (!records.is_empty()).then_some(SubscriptionHistory { records }),
        reading_the_data: section(first(root, ".subs-condensed-explainer").map(text), vec![]),
        faq: faq(&doc),
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "ipoji_tests.rs"]
mod tests;
