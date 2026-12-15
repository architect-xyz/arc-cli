//! `arc order`: place, list, read and cancel resting orders.

use super::api::read_data;
use super::explain_key;
use crate::api::{ApiError, Exchange, Order, OrderId, OrderStatus};
use crate::config::Settings;
use crate::ui::{browse, confirm, details, interactive, table, usd};
use anyhow::{Context, Result, bail, ensure};
use console::style;
use serde_json::{Map, Value};

/// The most output tokens of an order when none is given. The console uses the same.
pub const DEFAULT_MAX_TOKENS: u32 = 1024;

/// What `arc order` was asked for.
pub struct Orders {
    pub order_id: Option<OrderId>,
    pub status: Option<OrderStatus>,
    pub limit: u32,
    pub json: bool,
}

/// Lists the orders of the workspace and shows one. In a terminal the person
/// picks an order, reads it, and can cancel it while it rests. Otherwise the
/// command prints the first page, or the order named by `order_id`.
pub async fn orders(settings: &Settings, request: Orders) -> Result<()> {
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    if let Some(order_id) = &request.order_id {
        let reply = exchange.order(key, order_id).await.map_err(explain)?;
        return print_order(reply, request.json);
    }
    let empty = match request.status {
        Some(status) => format!("no {} orders", status.as_str()),
        None => "no orders".to_string(),
    };
    if request.json || !interactive() {
        let page = exchange
            .orders(key, request.status, request.limit, None)
            .await
            .map_err(explain)?;
        if request.json {
            println!("{}", serde_json::to_string_pretty(&page.data)?);
        } else if page.data.is_empty() {
            println!("{empty}");
        } else {
            println!("{}", orders_table(&page.data));
        }
        return Ok(());
    }
    browse(
        "Order",
        &empty,
        async |cursor| {
            let page = exchange
                .orders(key, request.status, request.limit, cursor.as_deref())
                .await
                .map_err(explain)?;
            Ok((page.data, page.next_cursor))
        },
        order_line,
        async |order: &Order| {
            let order_id: OrderId = order.id.parse()?;
            let order = read(exchange.order(key, &order_id).await.map_err(explain)?)?;
            println!("{}", order_detail(&order));
            if order.status == OrderStatus::Resting && confirm("Cancel this order?")? {
                let reply = exchange
                    .cancel_order(key, &order_id)
                    .await
                    .map_err(explain)?;
                print_cancelled(&read(reply)?);
            }
            Ok(())
        },
    )
    .await
}

/// What `arc order place` sends.
pub struct PlaceOrder {
    /// The prompt. `@file` reads a file, and `@-` reads stdin.
    pub prompt: String,
    pub model: Option<String>,
    pub cap_usd: f64,
    pub max_tokens: u32,
    pub expires_in_seconds: Option<u64>,
    pub idempotency_key: Option<String>,
    pub json: bool,
}

impl PlaceOrder {
    /// The body of `POST /v1/orders`: one user message, with the saved rules
    /// and the cap in its `exchange` block. An order runs later from the
    /// stored body, so the rules go in the body and not in a header.
    fn body(&self, model: &str, prompt: &str, rules: Option<&str>) -> Result<Value> {
        ensure!(
            self.cap_usd.is_finite() && self.cap_usd > 0.0,
            "`--cap` must be more than 0"
        );
        ensure!(!prompt.trim().is_empty(), "the prompt is empty");
        let mut exchange: Map<String, Value> = match rules {
            Some(rules) => serde_json::from_str(rules)
                .context("the saved rules are not a JSON object: run `arc config rules`")?,
            None => Map::new(),
        };
        exchange.insert("cap_usd".into(), self.cap_usd.into());
        let mut body = serde_json::json!({
            "request": {
                "model": model,
                "max_tokens": self.max_tokens,
                "messages": [{ "role": "user", "content": prompt }],
                "exchange": exchange,
            },
        });
        if let Some(seconds) = self.expires_in_seconds {
            body["expires_in_seconds"] = seconds.into();
        }
        Ok(body)
    }
}

/// Places an order. The exchange holds the cap from the balance at once.
pub async fn place(settings: &Settings, order: PlaceOrder) -> Result<()> {
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    let prompt =
        String::from_utf8(read_data(&order.prompt)?).context("the prompt is not UTF-8 text")?;
    let model = settings.model_for_run(order.model.as_deref());
    let body = order.body(&model, &prompt, settings.config.rules.as_deref())?;
    let idempotency_key = order
        .idempotency_key
        .clone()
        .unwrap_or_else(|| format!("arc-{}", uuid::Uuid::new_v4().simple()));
    let reply = exchange
        .place_order(key, &body, &idempotency_key)
        .await
        .map_err(explain)?;
    if order.json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
        return Ok(());
    }
    let placed = read(reply)?;
    println!(
        "{} placed {}: the exchange holds {} until it ends",
        style("✓").green().bold(),
        placed.id,
        nano_usd(placed.cap_nanos)
    );
    println!("{}", order_detail(&placed));
    match placed.cap_crosses() {
        Some(false) => println!(
            "{}",
            style("The lowest offer cap is above your cap, so the order waits for a lower price. A smaller `--max-tokens` makes the firm cap of each offer smaller.").yellow()
        ),
        None => println!(
            "{}",
            style(format!("No offer serves {} now. The order waits for one.", placed.model)).yellow()
        ),
        Some(true) => {}
    }
    Ok(())
}

/// Cancels a resting order. The exchange returns its cap to the balance.
pub async fn cancel(settings: &Settings, order_id: &OrderId, json: bool) -> Result<()> {
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    let reply = exchange
        .cancel_order(key, order_id)
        .await
        .map_err(explain)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
        return Ok(());
    }
    print_cancelled(&read(reply)?);
    Ok(())
}

/// How long an order may rest: seconds, or a number with `s`, `m`, `h` or `d`.
pub fn parse_expiry(raw: &str) -> Result<u64> {
    let raw = raw.trim();
    let (number, unit) = match raw.find(|c: char| !c.is_ascii_digit()) {
        Some(at) => raw.split_at(at),
        None => (raw, "s"),
    };
    let unit = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => bail!("`{raw}` is not a duration, such as 90, 30m, 6h or 1d"),
    };
    let seconds = number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .filter(|&s| s > 0);
    seconds.with_context(|| format!("`{raw}` is not a duration of more than 0, such as 30m"))
}

fn read(reply: Value) -> Result<Order> {
    serde_json::from_value(reply).context("the exchange sent an order this CLI cannot read")
}

fn print_order(reply: Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
    } else {
        println!("{}", order_detail(&read(reply)?));
    }
    Ok(())
}

fn print_cancelled(order: &Order) {
    println!(
        "{} cancelled {}: {} returns to the balance",
        style("✓").green().bold(),
        order.id,
        nano_usd(order.cap_nanos)
    );
}

fn nano_usd(nanos: i64) -> String {
    usd(nanos as f64 / 1e9)
}

/// A unix time as UTC `YYYY-MM-DD HH:MM:SS`.
fn at(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(
        || "-".to_string(),
        |t| t.format("%Y-%m-%d %H:%M:%S").to_string(),
    )
}

/// Why an order ended with no answer, in words, for the codes that the
/// exchange documents.
fn end_text(code: &str) -> Option<&'static str> {
    Some(match code {
        "cancelled" => "you cancelled it",
        "no_offer_crossed" => "no offer came down to the cap before the expiry",
        "offers_full" => "the offers at the cap were full until the expiry",
        "withdrawn" => "the exchange ended all resting orders; place it again later",
        "answer_lost" => {
            "the exchange lost the answer; a receipt shows the charge; contact support for a credit"
        }
        "invalid_credential" => "the key that placed it was revoked or expired",
        _ => return None,
    })
}

fn order_line(order: &Order) -> String {
    format!(
        "{}  {}  {:<11} {:>9}  {}",
        at(order.created_at),
        order.id,
        order.status.as_str(),
        nano_usd(order.cap_nanos),
        order.model,
    )
}

fn orders_table(orders: &[Order]) -> String {
    let rows: Vec<Vec<String>> = orders
        .iter()
        .map(|o| {
            vec![
                o.id.clone(),
                at(o.created_at),
                o.status.as_str().to_string(),
                o.model.clone(),
                nano_usd(o.cap_nanos),
                o.lowest_cap_nanos.map_or_else(|| "-".into(), nano_usd),
                at(o.ended_at.unwrap_or(o.expires_at)),
            ]
        })
        .collect();
    table(
        &[
            "order",
            "placed",
            "status",
            "model",
            "cap",
            "lowest cap",
            "ends",
        ],
        &rows,
    )
}

fn order_detail(order: &Order) -> String {
    let lowest = match (order.lowest_cap_nanos, order.cap_crosses()) {
        (Some(lowest), Some(false)) => format!("{} (above the cap)", nano_usd(lowest)),
        (Some(lowest), _) => nano_usd(lowest),
        (None, _) => "no offer".to_string(),
    };
    let mut rows: Vec<(&str, String)> = vec![
        ("order", order.id.clone()),
        ("status", order.status.as_str().to_string()),
        ("model", order.model.clone()),
        ("placed", at(order.created_at)),
        ("expires", at(order.expires_at)),
        ("cap", nano_usd(order.cap_nanos)),
        ("lowest cap", lowest),
        ("attempts", order.attempts.to_string()),
    ];
    if let Some(job_id) = &order.job_id {
        rows.push((
            "job",
            format!("{job_id} (`arc job {job_id}` shows the receipt)"),
        ));
    }
    if let Some(ended) = order.ended_at {
        rows.push(("ended", at(ended)));
    }
    if let Some(end) = &order.end {
        let text = end_text(&end.code).map_or(String::new(), |t| format!(": {t}"));
        rows.push(("end", format!("{}{text}", end.code)));
    }
    if let Some(deleted) = order.result_deleted_at {
        rows.push(("answer", format!("deleted {}", at(deleted))));
    } else if let Some(until) = order.result_expires_at.filter(|_| order.result.is_some()) {
        rows.push(("kept until", at(until)));
    }
    let mut out = details(rows);
    if let Some(answer) = order.answer() {
        out.push_str(&format!("{answer}\n"));
    }
    out
}

/// A refusal of an order call, in words for the person.
fn explain(e: anyhow::Error) -> anyhow::Error {
    let Some(refusal) = e.downcast_ref::<ApiError>() else {
        return e;
    };
    let advice = match refusal.code.as_str() {
        "insufficient_available_balance" => "lower `--cap`, or add funds to the workspace",
        "resting_order_limit" => {
            "cancel an order with `arc order cancel <id>`, or wait for one to end"
        }
        "order_needs_retention" => {
            "an order needs the exchange to store the request and the answer: check `arc config rules` and the guardrails of the workspace"
        }
        "order_not_found" => "`arc order` lists the orders of this workspace",
        _ if refusal.status.as_u16() == 403 => {
            "the saved API key cannot place or list orders: it needs the `spend` scope"
        }
        _ => return explain_key(e),
    };
    e.context(advice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(cap_usd: f64) -> PlaceOrder {
        PlaceOrder {
            prompt: String::new(),
            model: None,
            cap_usd,
            max_tokens: DEFAULT_MAX_TOKENS,
            expires_in_seconds: Some(3_600),
            idempotency_key: None,
            json: false,
        }
    }

    #[test]
    fn the_body_has_the_saved_rules_and_the_cap_in_the_exchange_block() {
        let rules = r#"{"retention_policy":"allowed","cap_usd":9}"#;
        let body = order(0.02).body("gpt-oss-120b", "hi", Some(rules)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "request": {
                    "model": "gpt-oss-120b",
                    "max_tokens": 1024,
                    "messages": [{ "role": "user", "content": "hi" }],
                    "exchange": { "retention_policy": "allowed", "cap_usd": 0.02 },
                },
                "expires_in_seconds": 3600,
            })
        );
    }

    #[test]
    fn a_body_needs_a_cap_and_a_prompt() {
        assert!(order(0.0).body("m", "hi", None).is_err());
        assert!(order(f64::NAN).body("m", "hi", None).is_err());
        assert!(order(0.02).body("m", "  ", None).is_err());
        assert!(order(0.02).body("m", "hi", Some("[1]")).is_err());
    }

    #[test]
    fn an_expiry_is_seconds_or_a_number_with_a_unit() {
        assert_eq!(parse_expiry("90").unwrap(), 90);
        assert_eq!(parse_expiry("30m").unwrap(), 1_800);
        assert_eq!(parse_expiry("6h").unwrap(), 21_600);
        assert_eq!(parse_expiry("1d").unwrap(), 86_400);
        for bad in ["0", "0h", "h", "1w", "-1", "1.5h", ""] {
            assert!(parse_expiry(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_order_id_is_ord_and_letters_or_digits() {
        assert_eq!(
            "ord_1a2B".parse::<OrderId>().unwrap().to_string(),
            "ord_1a2B"
        );
        for bad in ["ord_", "1a2b", "ord_../keys", "ord_a/cancel"] {
            assert!(bad.parse::<OrderId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn an_order_reads_an_unknown_state_and_its_answer() {
        let order: Order = serde_json::from_value(serde_json::json!({
            "id": "ord_1", "object": "order", "status": "paused_by_exchange", "model": "m",
            "created_at": 0, "expires_at": 60, "cap_nanos": 20_000_000,
            "lowest_cap_nanos": 26_000_000,
            "result": { "choices": [{ "message": { "content": "done" } }] },
        }))
        .unwrap();
        assert_eq!(order.status, OrderStatus::Unknown);
        assert_eq!(order.answer(), Some("done"));
        assert_eq!(order.cap_crosses(), Some(false));
    }
}
