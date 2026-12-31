//! The fixed IPO contract. Every provider returns these types and the public
//! JSON is their serialization, so changing provider cannot change the API.
//! `None` (JSON null) means the provider does not have the value.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime};
use serde::Serialize;

/// Serialized as ISO 8601 with an explicit offset.
pub type Timestamp = DateTime<FixedOffset>;

/// Interprets a source's wall-clock date and time as India time.
pub fn india_time(date: NaiveDate, time: NaiveTime) -> Option<Timestamp> {
    date.and_time(time)
        .and_local_timezone(FixedOffset::east_opt(5 * 3600 + 1800)?)
        .single()
}

/// Date-only source values denote midnight in India, never an implicit UTC date.
pub fn india_midnight(date: NaiveDate) -> Option<Timestamp> {
    india_time(date, NaiveTime::MIN)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Board {
    Mainboard,
    Sme,
}

impl Board {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mainboard" => Some(Self::Mainboard),
            "sme" => Some(Self::Sme),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mainboard => "mainboard",
            Self::Sme => "sme",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ListSection {
    /// Upcoming, open, or closed but not yet listed.
    Current,
    /// The newest page of listed IPOs.
    Recent,
    /// Older listed IPOs.
    Past,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Upcoming,
    Open,
    Closed,
    Listed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PriceBand {
    pub low: Option<f64>,
    pub high: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LotSize {
    pub shares: Option<f64>,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GmpQuote {
    pub amount: Option<f64>,
    pub percent: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoListItem {
    pub id: String,
    pub name: String,
    pub section: ListSection,
    pub status: Option<Status>,
    pub exchanges: Vec<String>,
    pub open: Option<Timestamp>,
    pub close: Option<Timestamp>,
    pub listing_date: Option<Timestamp>,
    pub price_band: PriceBand,
    pub lot_size: LotSize,
    pub issue_size_crore: Option<f64>,
    pub gmp: GmpQuote,
    pub subscribed_times: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoList {
    #[serde(rename = "type")]
    pub board: Board,
    pub page: u32,
    pub next_page: Option<u32>,
    pub count: usize,
    pub items: Vec<IpoListItem>,
}

impl IpoList {
    pub fn new(board: Board, page: u32, has_next: bool, items: Vec<IpoListItem>) -> Self {
        Self {
            board,
            page,
            next_page: has_next.then(|| page.saturating_add(1)),
            count: items.len(),
            items,
        }
    }
}

/// Prose and bullet content.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TextSection {
    pub description: Option<String>,
    pub items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Faq {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timetable {
    pub open_date: Option<Timestamp>,
    pub close_date: Option<Timestamp>,
    pub allotment_date: Option<Timestamp>,
    pub refund_date: Option<Timestamp>,
    pub demat_credit_date: Option<Timestamp>,
    pub listing_date: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub title: String,
    pub published_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSummary {
    pub price_band: PriceBand,
    pub face_value: Option<f64>,
    pub lot_size_shares: Option<f64>,
    pub issue_size_crore: Option<f64>,
    pub sale_type: Option<String>,
    pub exchanges: Vec<String>,
    pub registrar: Option<String>,
    pub minimum_investment: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LotCategory {
    pub category: String,
    pub lots: Option<f64>,
    pub shares: Option<f64>,
    pub amount: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StrengthsAndRisks {
    pub strengths: Vec<String>,
    pub risks: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinancialPeriod {
    pub date: Option<Timestamp>,
    pub revenue_from_operations_crore: Option<f64>,
    pub total_income_crore: Option<f64>,
    pub profit_after_tax_crore: Option<f64>,
    pub net_worth_crore: Option<f64>,
    pub total_borrowing_crore: Option<f64>,
    pub total_assets_crore: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueComparison {
    pub pre_issue: Option<f64>,
    pub post_issue: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kpis {
    pub eps: IssueComparison,
    pub pe_ratio: IssueComparison,
    pub market_cap_crore: IssueComparison,
}

/// `eps` and `pe` are post-issue figures; `Kpis` has both sides.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Valuation {
    pub eps: Option<f64>,
    pub pe: Option<f64>,
    pub roe: Option<f64>,
    pub roce: Option<f64>,
    pub ronw: Option<f64>,
    pub nav: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnchorInvestor {
    pub investor: String,
    pub fund_house: Option<String>,
    pub shares: Option<f64>,
    pub amount_crore: Option<f64>,
    pub anchor_book_percent: Option<f64>,
    pub issue_percent: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoDetail {
    pub id: String,
    pub name: Option<String>,
    pub timetable: Option<Timetable>,
    pub news: Option<Vec<NewsItem>>,
    pub issue_summary: Option<IssueSummary>,
    pub lot_size: Option<Vec<LotCategory>>,
    pub strengths_and_risks: Option<StrengthsAndRisks>,
    pub financials: Option<Vec<FinancialPeriod>>,
    pub kpis: Option<Kpis>,
    pub valuation: Option<Valuation>,
    pub objects: Option<TextSection>,
    pub anchors: Option<Vec<AnchorInvestor>>,
    pub about: Option<TextSection>,
    pub documents_overview: Option<TextSection>,
    pub documents: Option<TextSection>,
    pub bankers: Option<TextSection>,
    pub faq: Vec<Faq>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmpToday {
    pub gmp: Option<f64>,
    pub estimated_listing_price: Option<f64>,
    pub expected_gain: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmpDay {
    pub date: Option<Timestamp>,
    pub gmp: Option<f64>,
    /// "up" or "down".
    pub change: Option<String>,
    pub premium_percent: Option<f64>,
    pub kostak: Option<f64>,
    pub subject_to_sauda: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpectedListing {
    pub issue_price: Option<f64>,
    pub gmp: Option<f64>,
    pub listing_date: Option<Timestamp>,
    pub estimated_listing_price: Option<f64>,
    pub estimated_gain_percent: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartPoint {
    pub date: Option<Timestamp>,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoGmp {
    pub id: String,
    pub name: Option<String>,
    pub today: Option<GmpToday>,
    pub trend: Option<TextSection>,
    pub day_wise: Option<Vec<GmpDay>>,
    pub timetable: Option<Timetable>,
    pub expected_listing: Option<ExpectedListing>,
    pub reliability: Option<TextSection>,
    pub kostak_and_sauda: Option<TextSection>,
    pub company: Option<TextSection>,
    pub chart: Vec<ChartPoint>,
    pub faq: Vec<Faq>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiddingCategory {
    pub category: String,
    pub offered_shares: Option<f64>,
    pub applied_shares: Option<f64>,
    pub amount_crore: Option<f64>,
    pub subscription_times: Option<f64>,
}

/// Times subscribed per investor category.
#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionDay {
    pub date: Option<Timestamp>,
    pub qib: Option<f64>,
    pub nii: Option<f64>,
    pub bnii: Option<f64>,
    pub snii: Option<f64>,
    pub retail: Option<f64>,
    pub total: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionHistory {
    pub records: Vec<SubscriptionDay>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoSubscription {
    pub id: String,
    pub name: Option<String>,
    pub status: Option<TextSection>,
    pub live_bidding: Option<Vec<BiddingCategory>>,
    pub allotment_odds: Option<TextSection>,
    pub insights: Option<TextSection>,
    pub day_wise: Option<SubscriptionHistory>,
    pub timetable: Option<Timetable>,
    pub anchors: Option<Vec<AnchorInvestor>>,
    pub reading_the_data: Option<TextSection>,
    pub faq: Vec<Faq>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub score: Option<f64>,
    pub maximum_score: u32,
    pub consensus: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailedReview {
    pub general_review: Option<String>,
    pub listing_gains: Option<String>,
    pub short_term_strategy: Option<String>,
    pub long_term_strategy: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnalystReview {
    pub analyst: String,
    pub verdict: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpoReview {
    pub id: String,
    pub name: Option<String>,
    pub hero: Option<TextSection>,
    pub verdict: Option<Verdict>,
    pub detailed_review: Option<DetailedReview>,
    pub analyst_reviews: Option<Vec<AnalystReview>>,
    pub latest_reviews: Option<TextSection>,
    pub summary: Option<String>,
    pub faq: Vec<Faq>,
}
