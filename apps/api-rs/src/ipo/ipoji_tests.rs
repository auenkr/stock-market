use super::*;
use axum::{
    extract::{Query, State},
    response::{Html as Body, IntoResponse, Redirect},
    routing::get,
    Router,
};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn card(id: &str, badge: &str, dates: [&str; 2], stats: &[(&str, &str)], extra: &str) -> String {
    let stats: String = stats.iter().map(|(l, v)| format!(r#"<div class="ipo-card-body-stat"><span class="ipo-card-secondary-label">{l}</span><span class="ipo-card-body-value">{v}</span></div>"#)).collect();
    format!(
        r#"<article class="card ipo-card" data-agent-href="/ipo/{id}" data-ipo-board="sme"><h3 class="ipo-card-name">Acme  Cables IPO</h3>
      <div class="ipo-card-date"><time datetime="2050-01-01">{}</time> – <time datetime="2050-01-01">{}</time></div>
      <span class="ipo-card-status-badge"><i></i> {badge}</span>{stats}{extra}</article>"#,
        dates[0], dates[1]
    )
}

fn day(s: &str) -> NaiveDate {
    date(s).unwrap()
}

#[test]
fn cards_map_to_the_list_contract() {
    let html = card(
        "acme-ipo",
        "Allotment Awaited",
        ["Dec 28, 2026", "Dec 30, 2026"],
        &[
            ("Offer Price", "₹1,585-1,665"),
            ("Lot Size", "9"),
            ("Subscription", " 12.51x "),
            ("Issue Size", "₹1,200.5 Cr"),
        ],
        r#"<a rel="next" href="?page=1">Next</a>"#,
    );
    let (items, next) = parse_cards(&html, ListSection::Current, day("2026-12-30"));
    assert!(next);
    assert_eq!(
        serde_json::to_value(&items).unwrap(),
        json!([{
            "id": "acme-ipo", "name": "Acme Cables", "section": "current", "status": "closed", "exchanges": [],
            "open": "2026-12-28T00:00:00+05:30", "close": "2026-12-30T00:00:00+05:30", "listingDate": null,
            "priceBand": { "low": 1585.0, "high": 1665.0 }, "lotSize": { "shares": 9.0, "value": 14985.0 },
            "issueSizeCrore": 1200.5, "gmp": { "amount": null, "percent": null }, "subscribedTimes": 12.51
        }])
    );
}

#[test]
fn unannounced_values_are_null_not_placeholders() {
    let html = card(
        "acme-ipo",
        "",
        ["TBA", "TBA"],
        &[
            ("Offer Price", "₹N/A"),
            ("Lot Size", "N/A"),
            ("Issue Size", "₹960 Crores Fresh + 17.86 Crore shares OFS"),
        ],
        r#"<span class="ipo-card-market-badge">BSE, NSE</span>"#,
    );
    let (items, next) = parse_cards(&html, ListSection::Current, day("2026-12-30"));
    let item = &items[0];
    assert!(!next);
    assert_eq!(
        (item.open, item.close, item.issue_size_crore),
        (None, None, None)
    );
    assert_eq!(
        (&item.price_band, &item.lot_size),
        (&PriceBand::default(), &LotSize::default())
    );
    assert_eq!(item.status, Some(Status::Upcoming));
    assert_eq!(item.exchanges, ["BSE", "NSE"]);
}

#[test]
fn status_follows_dates_when_there_is_no_badge() {
    let html = card("acme-ipo", "", ["Dec 28, 2026", "Dec 30, 2026"], &[], "");
    for (today, expected) in [
        ("2026-12-27", Status::Upcoming),
        ("2026-12-28", Status::Open),
        ("2026-12-30", Status::Open),
        ("2026-12-31", Status::Closed),
    ] {
        assert_eq!(
            parse_cards(&html, ListSection::Current, day(today)).0[0].status,
            Some(expected),
            "{today}"
        );
    }
    assert_eq!(
        parse_cards(&html, ListSection::Past, day("2026-12-28")).0[0].status,
        Some(Status::Listed)
    );
}

#[test]
fn number_formats() {
    for (raw, expected) in [
        ("-251.86", Some(-251.86)),
        ("₹4.07/-", Some(4.07)),
        ("0.06 x", Some(0.06)),
        ("₹2,303.40 Cr.", Some(2303.40)),
        ("-", None),
        ("Cr.", None),
    ] {
        assert_eq!(number(raw), expected, "{raw}");
    }
    for (raw, expected) in [
        ("Approx 3,668 Crores", Some(3668.0)),
        ("₹435 Crores", Some(435.0)),
        ("74,45,000 shares (agg. up to ₹[.] Cr)", None),
        ("", None),
    ] {
        assert_eq!(crores(raw), expected, "{raw}");
    }
}

const DETAIL: &str = r##"<h1 id="ipo-page-heading">Acme IPO</h1>
<dl class="fact-item"><dt>Minimum Investment</dt><dd>₹14,946</dd></dl><dl class="fact-item"><dt>Issue size</dt><dd>₹1 Cr</dd></dl>
<section class="ipo-timeline"><ol>
 <li class="step"><p class="step-date">Dec 28, 2026</p><p class="step-label">Open Date</p></li>
 <li class="step"><p class="step-date">TBA</p><p class="step-label">Close Date</p></li>
 <li class="step"><p class="step-date">Jan 4, 2027</p><p class="step-label">Listing Date</p></li></ol></section>
<dl class="detail-list">
 <div class="detail-list__row"><dt>Issue price</dt><dd>₹100-106 per equity share</dd></div>
 <div class="detail-list__row"><dt>Lot size</dt><dd>141 shares</dd></div>
 <div class="detail-list__row"><dt>Face value</dt><dd>₹5 Per Equity Share</dd></div>
 <div class="detail-list__row"><dt>Issue size</dt><dd>₹435 Crores</dd></div>
 <div class="detail-list__row"><dt>Fresh issue</dt><dd>2,83,01,886 shares <br>(aggregating up to ₹300 crore)</dd></div>
 <div class="detail-list__row"><dt>Listing at</dt><dd>BSE, NSE</dd></div>
 <div class="detail-list__row"><dt>Registrar</dt><dd>MUFG Intime</dd></div>
 <div class="detail-list__row"><dt>Lead manager</dt><dd><span class="lm-body">Axis Capital Ltd., JM Financial Ltd.</span><button>Read more</button></dd></div></dl>
<div id="market-lot-size"><table><thead><tr><th>Application</th><th>Lots</th><th>Shares</th><th>Amount</th></tr></thead><tbody><tr><td>Retail (min) </td><td>1</td><td>141</td><td>₹14,946</td></tr></tbody></table></div>
<div id="documents"><div class="document-info"><h4>RHP</h4></div></div>
<div id="valuations"><div class="v-pair"><dt class="v-dt"><abbr>EPS Pre IPO</abbr></dt><dd class="v-dd">₹1.53/-</dd></div><div class="v-pair"><dt class="v-dt"><abbr>EPS Post IPO</abbr></dt><dd class="v-dd">₹4.07/-</dd></div><div class="v-pair"><dt class="v-dt">ROE</dt><dd class="v-dd">21.05%</dd></div></div>
<div id="financials"><table><tr><th></th><th>30-Sep-26</th><th>31-Mar-26</th></tr><tr><td>Assets</td><td>3,103.20 </td><td>571.66</td></tr><tr><td>Profit After Tax</td><td>-251.86</td><td>28.93</td></tr></table></div>
<p id="aboutCompany">Makes cables.<br><br>Since 1971.</p>
<dd id="issue-objective-0">Repay debt</dd><div class="strength-item"><div>Scale</div></div><div class="weakness-item"><div>Few customers</div></div>
<script type="application/ld+json">{"@type":"FAQPage","mainEntity":[{"name":"When?","acceptedAnswer":{"text":"Soon."}}]}</script>"##;

#[test]
fn detail_page_maps_to_the_contract() {
    let v = serde_json::to_value(parse_detail(DETAIL, "acme-ipo").unwrap()).unwrap();
    assert_eq!(v["name"], "Acme IPO");
    assert_eq!(
        v["timetable"],
        json!({"openDate": "2026-12-28T00:00:00+05:30", "closeDate": null, "allotmentDate": null, "refundDate": null, "dematCreditDate": null, "listingDate": "2027-01-04T00:00:00+05:30"})
    );
    assert_eq!(
        v["issueSummary"],
        json!({"priceBand": {"low": 100.0, "high": 106.0}, "faceValue": 5.0, "lotSizeShares": 141.0, "issueSizeCrore": 435.0, "saleType": "Fresh issue", "exchanges": ["BSE", "NSE"], "registrar": "MUFG Intime", "minimumInvestment": 14946.0})
    );
    assert_eq!(
        v["lotSize"],
        json!([{"category": "Retail (min)", "lots": 1.0, "shares": 141.0, "amount": 14946.0}])
    );
    assert_eq!(v["financials"][0]["date"], "2026-09-30T00:00:00+05:30");
    assert_eq!(v["financials"][0]["totalAssetsCrore"], 3103.2);
    assert_eq!(v["financials"][0]["profitAfterTaxCrore"], -251.86);
    assert_eq!(
        v["kpis"]["eps"],
        json!({"preIssue": 1.53, "postIssue": 4.07})
    );
    assert_eq!(
        (&v["valuation"]["eps"], &v["valuation"]["roe"]),
        (&json!(4.07), &json!(21.05))
    );
    assert_eq!(
        v["bankers"]["items"],
        json!(["Axis Capital Ltd.", "JM Financial Ltd."])
    );
    assert_eq!(v["documents"]["items"], json!(["RHP"]));
    assert_eq!(v["objects"]["items"], json!(["Repay debt"]));
    assert_eq!(v["about"]["description"], "Makes cables. Since 1971.");
    assert_eq!(
        v["strengthsAndRisks"],
        json!({"strengths": ["Scale"], "risks": ["Few customers"]})
    );
    assert_eq!(v["faq"], json!([{"question": "When?", "answer": "Soon."}]));
    assert!(v["news"].is_null() && v["anchors"].is_null());
    assert_eq!(
        parse_detail("<h1>Maintenance</h1>", "acme-ipo")
            .unwrap_err()
            .status,
        502
    );
}

const SUBSCRIPTION: &str = r#"<p class="subs-answer">Subscribed 6.09x.</p><p class="subs-allotment-line">About 1 in 4.</p>
<div><h2 id="subscription-shares-heading">Shares</h2><div><table><tr><th>Category</th><th>Offer</th><th>Applied</th><th>Times</th></tr>
 <tr><td><strong>SNIIs</strong> (&lt;10L)</td><td>2051894</td><td>28706895</td><td>13.99</td></tr><tr><td colspan="4">Total Applications 4,74,939</td></tr></table></div></div>
<div><h2 id="subscription-crores-heading">Crores</h2><div><table><tr><th>Category</th><th>Offered</th><th>Demand</th><th>Times</th></tr><tr><td><strong>SNIIs </strong> (&lt;10L)</td><td>21.75</td><td>304.29</td><td>13.99</td></tr></table></div></div>
<section id="day-wise-subscription"><table><thead><tr><th>As on</th></tr></thead><tbody><tr><td><span>Day 1</span><div class="daywise-date">28 Dec 2026</div><div class="daywise-time">5:00 PM</div></td><td>0.06x</td><td><div>0.41x</div><div><div>0.37x</div><div>0.50x</div></div></td><td>0.55x</td><td>0.38x</td></tr></tbody></table></section>
<section class="subscription-container"><h2>What this means for allotment</h2><p>Oversubscribed.</p><p class="subs-issue-meta">Registrar</p></section>"#;

#[test]
fn subscription_page_maps_to_the_contract() {
    let v = serde_json::to_value(parse_subscription(SUBSCRIPTION, "acme-ipo")).unwrap();
    assert_eq!(
        v["liveBidding"],
        json!([{"category": "SNIIs (<10L)", "offeredShares": 2051894.0, "appliedShares": 28706895.0, "amountCrore": 304.29, "subscriptionTimes": 13.99}])
    );
    assert_eq!(
        v["dayWise"]["records"],
        json!([{"date": "2026-12-28T17:00:00+05:30", "qib": 0.06, "nii": 0.41, "bnii": 0.37, "snii": 0.5, "retail": 0.55, "total": 0.38}])
    );
    assert_eq!(v["status"]["description"], "Subscribed 6.09x.");
    assert_eq!(v["insights"]["description"], "Oversubscribed.");
    let empty = serde_json::to_value(parse_subscription("", "acme-ipo")).unwrap();
    assert!(empty["liveBidding"].is_null() && empty["dayWise"].is_null());
}

#[tokio::test]
async fn lists_combine_sections_enrich_and_stop_after_the_last_page() {
    const CALENDAR: &str = r#"<table><tr class="ipo-row"><td><a href="/ipo/old-ipo">Old</a><div class="company-badges"><span class="badge">NSE</span></div></td><td>18 Dec 2026</td><td>22 Dec 2026</td><td>28 Dec 2026</td><td>₹10-12</td><td>100</td><td>₹5 Crs</td></tr></table>"#;
    let calendar_hits = Arc::new(AtomicUsize::new(0));
    let listed = |Query(q): Query<HashMap<String, String>>| async move {
        match q.get("page").map(String::as_str) {
            None => Body(card(
                "old-ipo",
                "Listed",
                ["Dec 18, 2026", "Dec 22, 2026"],
                &[("Offer Price", "₹10-12")],
                r#"<a rel="next" href="?page=1"></a>"#,
            ))
            .into_response(),
            Some("1") => Body(card(
                "older-ipo",
                "Listed",
                ["Dec 1, 2026", "Dec 3, 2026"],
                &[],
                "",
            ))
            .into_response(),
            _ => Redirect::to("/ipo/listed-ipo").into_response(),
        }
    };
    let upcoming = |Query(q): Query<HashMap<String, String>>| async move {
        if q.contains_key("page") {
            Redirect::to("/ipo/upcoming-ipo").into_response()
        } else {
            Body(card("new-ipo", "", ["TBA", "TBA"], &[], "")).into_response()
        }
    };
    let app = Router::new()
        .route(
            "/ipo/current-ipo",
            get(|| async { Body(card("new-ipo", "", ["TBA", "TBA"], &[], "")) }),
        )
        .route("/ipo/upcoming-ipo", get(upcoming))
        .route("/ipo/listed-ipo", get(listed))
        .route("/sme-ipo/current-ipo", get(|| async { Body("") }))
        .route("/sme-ipo/upcoming-ipo", get(|| async { Body("") }))
        .route("/sme-ipo/listed-ipo", get(|| async { Body("redesigned") }))
        .route("/ipo/acme-ipo", get(|| async { Body(DETAIL) }))
        .route(
            "/ipo-subscription/acme-ipo",
            get(|| async { Body(SUBSCRIPTION) }),
        )
        .route(
            "/ipo-list",
            get(|State(hits): State<Arc<AtomicUsize>>| async move {
                hits.fetch_add(1, Ordering::SeqCst);
                Body(CALENDAR)
            }),
        )
        .with_state(calendar_hits.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = IpoJi::new(&format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let one = provider.list(Board::Mainboard, 1).await.unwrap();
    let ids = |list: &IpoList| {
        list.items
            .iter()
            .map(|i| (i.id.clone(), i.section))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&one),
        [
            ("new-ipo".into(), ListSection::Current),
            ("old-ipo".into(), ListSection::Recent)
        ],
        "duplicates are dropped"
    );
    assert_eq!((one.next_page, one.count), (Some(2), 2));
    assert_eq!(one.items[1].listing_date, midnight("2026-12-28"));
    assert_eq!(one.items[1].exchanges, ["NSE"]);
    assert_eq!(
        one.items[1].lot_size,
        LotSize {
            shares: Some(100.0),
            value: Some(1200.0)
        }
    );

    let two = provider.list(Board::Mainboard, 2).await.unwrap();
    assert_eq!(ids(&two), [("older-ipo".into(), ListSection::Past)]);
    assert_eq!(two.next_page, None);
    assert_eq!(
        calendar_hits.load(Ordering::SeqCst),
        1,
        "calendar is shared by pages"
    );
    let three = provider.list(Board::Mainboard, 3).await.unwrap();
    assert_eq!(
        (three.count, three.next_page),
        (0, None),
        "a redirect to page one is not a page"
    );
    assert_eq!(
        provider.list(Board::Sme, 1).await.unwrap_err().status,
        502,
        "a changed layout is not an empty list"
    );

    let gmp = provider.gmp("acme-ipo").await.unwrap();
    assert!(gmp.today.is_none() && gmp.chart.is_empty());
    assert_eq!(gmp.expected_listing.unwrap().issue_price, Some(106.0));
    let subscription = provider.subscription("acme-ipo").await.unwrap();
    assert_eq!(subscription.name.as_deref(), Some("Acme IPO"));
    assert_eq!(
        subscription.timetable.unwrap().open_date,
        midnight("2026-12-28")
    );
    assert!(provider.review("acme-ipo").await.unwrap().verdict.is_none());
    assert_eq!(
        provider.detail("missing-ipo").await.unwrap_err().status,
        404
    );
    server.abort();
}
