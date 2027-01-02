//! Requests, quotes, messages and the sign-in.

use crate::support::{FIRST, Gateway, QUOTE, SECOND, terms};
use serde_json::{Value, json};

#[test]
fn the_inbox_reads_each_page_and_names_the_models() {
    let gateway = Gateway::start();
    let shown = gateway.ok(&["requests"]);
    for text in [FIRST, SECOND, "gpt-oss-120b", "$2500.00/mo", "needs answer"] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    let rows: Value = serde_json::from_str(&gateway.ok(&["requests", "--json"])).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert!(gateway.ok(&["list"]).contains("Acme GPU"));
    assert!(
        gateway
            .ok(&["contracts"])
            .contains("waiting for deployment")
    );
}

#[test]
fn a_quote_offers_the_terms_of_the_request_at_exact_prices() {
    let gateway = Gateway::start();
    let args = [
        "quote",
        "aaaa",
        "--input",
        "0.1",
        "--output",
        "0.4",
        "--cache-read",
        "0.01",
        "-m",
        "hi",
    ];
    let unconfirmed = gateway.fails("lqc_seller", &args);
    assert!(unconfirmed.contains("--yes"), "{unconfirmed}");
    let dry: Value =
        serde_json::from_str(&gateway.ok(&[&args[..], &["--dry-run"]].concat())).unwrap();
    assert_eq!(gateway.changes(), []);

    gateway.ok(&[&args[..], &["--yes"]].concat());
    let expected = json!({
        "terms": terms(),
        "prices": {
            "input_usd_per_mtok": 0.10, "output_usd_per_mtok": 0.40,
            "cache_read_nanos_per_mtok": 10_000_000,
        },
        "body": "hi",
    });
    assert_eq!(dry, expected);
    let path = format!("/v1/account/providers/acme/reservations/requests/{FIRST}/quote");
    assert_eq!(gateway.changes(), [("POST".into(), path, expected)]);
}

#[test]
fn a_quote_file_keeps_its_own_terms_or_takes_those_of_the_request() {
    let gateway = Gateway::start();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("quote.json");
    let prices = json!({ "rates": [{ "billable": "images", "nanos_per_unit": 5 }] });
    std::fs::write(&file, json!({ "prices": prices }).to_string()).unwrap();
    let args = [
        "quote",
        "aaaa",
        "--dry-run",
        "--file",
        file.to_str().unwrap(),
    ];
    let body: Value = serde_json::from_str(&gateway.ok(&args)).unwrap();
    assert_eq!(body, json!({ "prices": prices, "terms": terms() }));

    std::fs::write(&file, r#"{"prices":{},"terms":{"term_months":6}}"#).unwrap();
    let body: Value = serde_json::from_str(&gateway.ok(&args)).unwrap();
    assert_eq!(body["terms"], json!({ "term_months": 6 }));
}

#[test]
fn a_decline_and_a_reply_go_to_the_request_and_to_its_quote() {
    let gateway = Gateway::start();
    gateway.ok(&["decline", "aaaa", "--yes", "-m", "sold out"]);
    gateway.ok(&["reply", "bbbb", "yes"]);
    let base = "/v1/account/providers/acme/reservations";
    assert_eq!(
        gateway.changes(),
        [
            (
                "POST".into(),
                format!("{base}/requests/{FIRST}/decline"),
                json!({ "body": "sold out" })
            ),
            (
                "POST".into(),
                format!("{base}/quotes/{QUOTE}/messages"),
                json!({ "body": "yes" })
            ),
        ]
    );
    let no_quote = gateway.fails("lqc_seller", &["reply", "aaaa", "yes"]);
    assert!(no_quote.contains("no quote yet"), "{no_quote}");
    let shown = gateway.ok(&["messages", "bbbb"]);
    assert!(shown.contains("can you[2J go lower?"), "{shown:?}");
}

#[test]
fn a_refused_sign_in_says_how_to_sign_in_again() {
    let gateway = Gateway::start();
    for (token, text) in [
        ("lqc_old", "approve it again"),
        ("lqc_ended", "sign-in ended"),
        ("", "not signed in as a provider"),
    ] {
        let error = gateway.fails(token, &["requests"]);
        assert!(error.contains(text), "{token}: {error}");
        assert!(error.contains("arc login --provider"), "{token}: {error}");
    }
    let named = gateway.fails("lqc_seller", &["requests", "--provider", "other"]);
    assert!(
        named.contains("unknown_provider") && !named.contains('\u{1b}'),
        "{named:?}"
    );
    let unsafe_name = gateway.fails("lqc_seller", &["requests", "--provider", "../x"]);
    assert!(unsafe_name.contains("is not the handle"), "{unsafe_name}");
}
