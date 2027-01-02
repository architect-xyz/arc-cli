//! Deployments, listings, bulk prices and the pause.

use crate::support::{CONTRACT, DEPLOYMENT, Gateway, LISTING, MODEL};
use serde_json::{Value, json};

const BASE: &str = "/v1/account/providers/acme";

#[test]
fn a_listing_is_posted_with_exact_rates_and_closed_by_its_id() {
    let gateway = Gateway::start();
    let args = [
        "listings",
        "post",
        "--deployment",
        "oss-fast",
        "--input",
        "0.1",
        "--output",
        "0.4",
        "--cache-read",
        "0.01",
        "--uptime",
        "99.9",
        "--requests-per-day",
        "100000",
        "--size",
        "spend=100,rpd=2000,rpm=300,months=3",
        "--size",
        "spend=200,rpd=4000,rpm=600,months=6",
    ];
    let unconfirmed = gateway.fails("lqc_seller", &args);
    assert!(unconfirmed.contains("$100.00/mo for 3 mo"), "{unconfirmed}");
    let dry = gateway.ok(&[&args[..], &["--dry-run"]].concat());
    assert_eq!(gateway.changes(), []);

    gateway.ok(&[&args[..], &["--yes"]].concat());
    gateway.ok(&["listings", "close", "ffff", "--yes"]);
    let body = json!({
        "deployment_id": DEPLOYMENT,
        "rates": {
            "input_nanos_per_mtok": 100_000_000, "output_nanos_per_mtok": 400_000_000,
            "cache_read_nanos_per_mtok": 10_000_000,
        },
        "min_uptime_bps": 9990, "soc2": "none", "requests_per_day": 100_000,
        "sizes": [
            { "monthly_spend_nanos": 100_000_000_000_i64, "requests_per_day": 2000,
              "requests_per_minute": 300, "term_months": 3 },
            { "monthly_spend_nanos": 200_000_000_000_i64, "requests_per_day": 4000,
              "requests_per_minute": 600, "term_months": 6 },
        ],
    });
    assert_eq!(serde_json::from_str::<Value>(&dry).unwrap(), body);
    let listings = format!("{BASE}/reservations/listings");
    assert_eq!(
        gateway.changes(),
        [
            ("POST".into(), listings.clone(), body),
            (
                "POST".into(),
                format!("{listings}/{LISTING}/close"),
                Value::Null
            ),
        ]
    );
}

#[test]
fn a_bulk_price_names_the_model_and_has_both_prices_or_none() {
    let gateway = Gateway::start();
    gateway.ok(&[
        "bulk-prices",
        "set",
        "gpt-oss-120b",
        "--input",
        "0.1",
        "--output",
        "0.4",
    ]);
    gateway.ok(&["bulk-prices", "set", "gpt-oss-120b"]);
    gateway.ok(&["bulk-prices", "remove", "gpt-oss-120b"]);
    let path = format!("{BASE}/reservations/indications/{MODEL}");
    assert_eq!(
        gateway.changes(),
        [
            (
                "PUT".into(),
                path.clone(),
                json!({ "input_usd_per_mtok": 0.10, "output_usd_per_mtok": 0.40 })
            ),
            ("PUT".into(), path.clone(), json!({})),
            ("DELETE".into(), path, Value::Null),
        ]
    );
    let unknown = gateway.fails("lqc_seller", &["bulk-prices", "remove", "other"]);
    assert!(unknown.contains("no approved model"), "{unknown}");
}

#[test]
fn a_link_and_a_pause_wait_for_a_yes() {
    let gateway = Gateway::start();
    for args in [&["link", "eeee", "oss-fast"][..], &["pause"]] {
        let refused = gateway.fails("lqc_seller", args);
        assert!(refused.contains("--yes"), "{refused}");
    }
    assert_eq!(gateway.changes(), []);
    gateway.ok(&["link", "eeee", "dddd", "--yes"]);
    gateway.ok(&["pause", "--yes"]);
    gateway.ok(&["resume"]);
    let pause = format!("{BASE}/pause");
    assert_eq!(
        gateway.changes(),
        [
            (
                "PUT".into(),
                format!("{BASE}/reservations/contracts/{CONTRACT}/deployment"),
                json!({ "deployment_id": DEPLOYMENT })
            ),
            ("POST".into(), pause.clone(), json!({ "paused": true })),
            ("POST".into(), pause, json!({ "paused": false })),
        ]
    );
}

#[test]
fn the_lists_show_names_and_prices() {
    let gateway = Gateway::start();
    for (args, text) in [
        (&["deployments"][..], "oss-fast"),
        (&["listings"], "$100.00/mo for 3 mo"),
        (&["bulk-prices"], "gpt-oss-120b"),
    ] {
        let shown = gateway.ok(args);
        assert!(shown.contains(text), "{args:?}: {shown}");
    }
}
