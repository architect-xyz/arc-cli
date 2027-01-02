//! A fake account gateway, and runs of the `arc-provider` binary against it.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

pub const MODEL: &str = "0b9a3c1e-0000-4000-8000-000000000001";
pub const FIRST: &str = "aaaa1111-0000-4000-8000-000000000001";
pub const SECOND: &str = "bbbb2222-0000-4000-8000-000000000002";
pub const QUOTE: &str = "cccc3333-0000-4000-8000-000000000003";
pub const DEPLOYMENT: &str = "dddd4444-0000-4000-8000-000000000004";
pub const CONTRACT: &str = "eeee5555-0000-4000-8000-000000000005";
pub const LISTING: &str = "ffff6666-0000-4000-8000-000000000006";

/// The requests that the gateway got: method, path with query, body.
type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

pub struct Gateway {
    origin: String,
    calls: Calls,
    _runtime: tokio::runtime::Runtime,
}

pub fn terms() -> Value {
    json!({
        "monthly_spend_nanos": 2_500_000_000_000_i64,
        "tokens_per_minute": 100_000,
        "requests_per_minute": 60,
        "min_output_tokens_per_second": 0,
        "start_month": "2027-02",
        "term_months": 3,
        "min_uptime_bps": 9990,
        "regions": [],
        "soc2": "none",
        "max_ttft_ms": null,
        "quantities": [],
    })
}

fn invitation(id: &str, state: &str, quote: Value) -> Value {
    json!({
        "request": {
            "id": id, "registry_model_id": MODEL, "terms": terms(),
            "state": "OPEN", "created_at": "2027-01-01T10:00:00Z",
        },
        "buyer_record": null, "state": state, "buyer_replied": false, "quote": quote,
    })
}

fn quote() -> Value {
    json!({
        "id": QUOTE, "revision": 1, "state": "SENT", "monthly_fee_usd": 2500.0,
        "prices": {
            "input_usd_per_mtok": 0.1, "output_usd_per_mtok": 0.4, "rates": [],
        },
    })
}

async fn answer(
    State(calls): State<Calls>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let sent = serde_json::from_slice(&body).unwrap_or(Value::Null);
    calls
        .lock()
        .unwrap()
        .push((method.to_string(), uri.to_string(), sent));
    let refuse = |status: StatusCode, code: &str| {
        let body = json!({ "error": { "code": code, "message": "no \u{1b}[2J entry" } });
        (status, Json(body)).into_response()
    };
    match headers["authorization"].to_str().unwrap() {
        "Bearer lqc_seller" => {}
        "Bearer lqc_old" => return refuse(StatusCode::FORBIDDEN, "insufficient_scope"),
        _ => return refuse(StatusCode::UNAUTHORIZED, "invalid_cli_token"),
    }
    let base = "/v1/account/providers/acme";
    let path = uri.path();
    let Some(rest) = path.strip_prefix(base) else {
        return match path {
            "/v1/account/providers" => Json(json!([{
                "provider_id": "p", "slug": "acme", "display_name": "Acme GPU",
                "status": "ADMITTED", "paused_at": null, "reservations_enabled": true,
            }]))
            .into_response(),
            "/v1/account/model-registry" => {
                Json(json!([{ "id": MODEL, "name": "gpt-oss-120b" }])).into_response()
            }
            _ => refuse(StatusCode::NOT_FOUND, "unknown_provider"),
        };
    };
    match (method.as_str(), rest) {
        ("GET", "/reservations/requests") => {
            let second = uri.query().unwrap_or_default().contains("before=page2");
            if second {
                let page =
                    json!({ "counts": {}, "requests": [invitation(SECOND, "ANSWERED", quote())] });
                return Json(page).into_response();
            }
            let page = json!({ "counts": {}, "requests": [invitation(FIRST, "NEEDS_ANSWER", Value::Null)] });
            ([("x-next-cursor", "page2")], Json(page)).into_response()
        }
        ("GET", "/reservations/contracts") => Json(json!([{
            "id": CONTRACT, "registry_model_id": MODEL, "terms": terms(),
            "status": "waiting_for_deployment", "monthly_fee_usd": 2500.0,
            "used_this_month_usd": 0.0, "deployment_id": null,
        }]))
        .into_response(),
        ("GET", "/models") => Json(json!([{
            "id": DEPLOYMENT, "deployment_name": "oss-fast", "model": "gpt-oss-120b",
            "model_deployment": "acme/oss-fast", "status": "LISTED", "region": "us",
            "paused_at": null, "committed": false,
        }]))
        .into_response(),
        ("GET", "/reservations/listings") => Json(json!([{
            "id": LISTING, "deployment_id": DEPLOYMENT, "closed_at": null, "serving": true,
            "rates": { "input_nanos_per_mtok": 100_000_000, "output_nanos_per_mtok": 400_000_000 },
            "requests_per_day": 100_000, "sold_requests_per_day": 2_000,
            "sizes": [{ "monthly_spend_nanos": 100_000_000_000_i64, "term_months": 3 }],
        }]))
        .into_response(),
        ("GET", "/reservations/indications") => Json(json!([{
            "registry_model_id": MODEL, "input_usd_per_mtok": 0.1, "output_usd_per_mtok": 0.4,
            "priced_at": "2027-01-01T10:00:00Z",
        }]))
        .into_response(),
        ("DELETE", _) => StatusCode::NO_CONTENT.into_response(),
        ("GET", p) if p.ends_with("/messages") => Json(json!([{
            "author": "buyer", "event": "REPLY", "body": "can you\u{1b}[2J go lower?",
            "created_at": "2027-01-02T10:00:00Z",
        }]))
        .into_response(),
        ("POST", p) if p.ends_with("/quote") => Json(quote()).into_response(),
        ("POST" | "PUT", _) => Json(json!({})).into_response(),
        _ => refuse(StatusCode::NOT_FOUND, "unknown"),
    }
}

impl Gateway {
    pub fn start() -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let calls = Calls::default();
        let app = Router::new().fallback(answer).with_state(calls.clone());
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move { axum::serve(listener, app).await });
        Self {
            origin,
            calls,
            _runtime: runtime,
        }
    }

    fn run_as(&self, token: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_arc-provider"))
            .args(args)
            .env_clear()
            .env("INFERENCE_ADDON_PROTOCOL", "2")
            .env("INFERENCE_ACCOUNT_URL", &self.origin)
            .env("INFERENCE_WORKSPACE", "seller")
            .env("INFERENCE_PROVIDER_TOKEN", token)
            .output()
            .unwrap()
    }

    pub fn ok(&self, args: &[&str]) -> String {
        let output = self.run_as("lqc_seller", args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        String::from_utf8(output.stdout).unwrap()
    }

    pub fn fails(&self, token: &str, args: &[&str]) -> String {
        let output = self.run_as(token, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        stderr(&output)
    }

    /// Each change that the program sent: method, path and body.
    pub fn changes(&self) -> Vec<(String, String, Value)> {
        let calls = self.calls.lock().unwrap();
        calls
            .iter()
            .filter(|(method, ..)| method != "GET")
            .cloned()
            .collect()
    }
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
