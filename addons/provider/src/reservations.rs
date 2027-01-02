//! Reservation requests, quotes, messages and contracts.

use crate::models::Models;
use crate::money::Usd;
use crate::providers::Provider;
use crate::rows::find;
use crate::view;
use anyhow::{Context, Result, bail};
use clap::Args;
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const REQUESTS: &str = "/reservations/requests";
pub const CONTRACTS: &str = "/reservations/contracts";

#[derive(Args)]
pub struct QuoteArgs {
    /// The id of the request, or the start of it
    pub request: String,
    /// USD for 1M input tokens
    #[arg(long, value_name = "USD", required_unless_present = "file")]
    pub input: Option<Usd>,
    /// USD for 1M output tokens
    #[arg(long, value_name = "USD", required_unless_present = "file")]
    pub output: Option<Usd>,
    /// USD for 1M input tokens that the cache holds
    #[arg(long, value_name = "USD")]
    pub cache_read: Option<Usd>,
    /// USD for 1M tokens that a request writes to the 5-minute cache
    #[arg(long, value_name = "USD", requires = "cache_read")]
    pub cache_write_short: Option<Usd>,
    /// USD for 1M tokens that a request writes to the 1-hour cache
    #[arg(long, value_name = "USD", requires = "cache_read")]
    pub cache_write_long: Option<Usd>,
    /// A note to the buyer
    #[arg(long, short)]
    pub message: Option<String>,
    /// Read the quote from a JSON file, as `--dry-run` prints it. Use it to
    /// offer other terms, or to price a request that is not for tokens.
    #[arg(
        long,
        value_name = "PATH",
        conflicts_with_all = ["input", "output", "cache_read", "message"]
    )]
    pub file: Option<PathBuf>,
    /// Print the quote as JSON and send nothing
    #[arg(long)]
    pub dry_run: bool,
    /// Send without a question
    #[arg(long, short)]
    pub yes: bool,
}

/// Each request of the inbox, newest first.
async fn inbox(provider: &Provider<'_>) -> Result<Vec<Value>> {
    provider
        .client
        .all(&provider.path(REQUESTS), |mut page| page["requests"].take())
        .await
}

async fn find_request(provider: &Provider<'_>, typed: &str) -> Result<Value> {
    find(
        inbox(provider).await?,
        |row| &row["request"]["id"],
        typed,
        "request",
    )
}

/// The path of the conversation with a buyer, which starts with a quote.
async fn quote_path(provider: &Provider<'_>, request: &str, rest: &str) -> Result<String> {
    let row = find_request(provider, request).await?;
    let quote = row["quote"]["id"]
        .as_str()
        .context("this request has no quote yet: run `arc provider quote` first")?;
    Ok(provider.path(&format!("/reservations/quotes/{quote}{rest}")))
}

pub async fn requests(provider: &Provider<'_>, all: bool, json: bool) -> Result<()> {
    let (rows, models) = tokio::try_join!(inbox(provider), Models::load(provider.client))?;
    let rows: Vec<Value> = rows
        .into_iter()
        .filter(|row| all || row["state"] != "CLOSED")
        .collect();
    if json {
        return view::json(&Value::Array(rows));
    }
    if rows.is_empty() {
        println!(
            "no reservation requests{}",
            if all {
                ""
            } else {
                " are open: add --all for the closed ones"
            }
        );
        return Ok(());
    }
    let lines: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let request = &row["request"];
            let replied = if row["buyer_replied"] == true {
                ", buyer replied"
            } else {
                ""
            };
            vec![
                view::text(&request["id"]),
                models.name(&request["registry_model_id"]),
                commitment(&request["terms"]),
                start(&request["terms"]),
                format!("{} mo", view::text(&request["terms"]["term_months"])),
                format!("{}{replied}", view::state(&row["state"])),
            ]
        })
        .collect();
    println!(
        "{}",
        view::table(
            &["request", "model", "commits", "start", "term", "state"],
            &lines
        )
    );
    Ok(())
}

pub async fn show(provider: &Provider<'_>, typed: &str, json: bool) -> Result<()> {
    let (row, models) =
        tokio::try_join!(find_request(provider, typed), Models::load(provider.client))?;
    if json {
        return view::json(&row);
    }
    let request = &row["request"];
    println!("request  {}", view::text(&request["id"]));
    println!("model    {}", models.name(&request["registry_model_id"]));
    println!("state    {}", view::state(&row["state"]));
    println!("asked    {}", view::day(&request["created_at"]));
    print_terms(&request["terms"]);
    let record = &row["buyer_record"];
    if !record.is_null() {
        println!(
            "buyer    since {}, {} contracts, {} months paid, {} late",
            view::day(&record["since"]),
            view::text(&record["contracts_signed"]),
            view::text(&record["months_paid"]),
            view::text(&record["months_late"]),
        );
    }
    let quote = &row["quote"];
    if !quote.is_null() {
        println!(
            "\nyour quote, revision {}: {}",
            view::text(&quote["revision"]),
            view::state(&quote["state"])
        );
        print_prices(quote);
    }
    Ok(())
}

pub async fn quote(provider: &Provider<'_>, args: QuoteArgs, json: bool) -> Result<()> {
    let (row, models) = tokio::try_join!(
        find_request(provider, &args.request),
        Models::load(provider.client)
    )?;
    let request = &row["request"];
    let body = quote_body(&args, &request["terms"])?;
    if args.dry_run {
        return view::json(&body);
    }
    view::confirm(
        &format!(
            "Offer {} at {}, {} for {} months? The buyer can accept it at once.",
            models.name(&request["registry_model_id"]),
            prices(&body["prices"]),
            commitment(&body["terms"]),
            view::text(&body["terms"]["term_months"]),
        ),
        args.yes,
    )?;
    let id = view::text(&request["id"]);
    let path = provider.path(&format!("{REQUESTS}/{id}/quote"));
    let sent = provider
        .client
        .call(Method::POST, &path, Some(&body))
        .await?;
    if json {
        return view::json(&sent);
    }
    println!("sent quote revision {}", view::text(&sent["revision"]));
    print_prices(&sent);
    Ok(())
}

/// The quote to send. It offers the terms that the buyer asked for, unless the
/// file has its own.
fn quote_body(args: &QuoteArgs, asked: &Value) -> Result<Value> {
    if let Some(path) = &args.file {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let mut body: Map<String, Value> = serde_json::from_str(&text)
            .with_context(|| format!("{} is not a JSON object", path.display()))?;
        if !body.contains_key("prices") {
            bail!("{} has no `prices`", path.display());
        }
        body.entry("terms").or_insert_with(|| asked.clone());
        return Ok(Value::Object(body));
    }
    if asked["quantities"]
        .as_array()
        .is_some_and(|q| !q.is_empty())
    {
        bail!(
            "this request is not for tokens: write the `prices` to a JSON file and send it with --file"
        );
    }
    let (Some(input), Some(output)) = (args.input, args.output) else {
        bail!("add --input and --output");
    };
    let mut prices = Map::new();
    prices.insert("input_usd_per_mtok".into(), input.to_json()?);
    prices.insert("output_usd_per_mtok".into(), output.to_json()?);
    for (name, rate) in [
        ("cache_read_nanos_per_mtok", args.cache_read),
        ("cache_write_short_nanos_per_mtok", args.cache_write_short),
        ("cache_write_long_nanos_per_mtok", args.cache_write_long),
    ] {
        if let Some(rate) = rate {
            prices.insert(name.into(), rate.0.into());
        }
    }
    Ok(json!({
        "terms": asked,
        "prices": prices,
        "body": args.message.as_deref().unwrap_or_default(),
    }))
}

pub async fn decline(
    provider: &Provider<'_>,
    typed: &str,
    message: Option<String>,
    yes: bool,
    json: bool,
) -> Result<()> {
    let row = find_request(provider, typed).await?;
    let id = view::text(&row["request"]["id"]);
    view::confirm(&format!("Decline request {id}?"), yes)?;
    let path = provider.path(&format!("{REQUESTS}/{id}/decline"));
    let body = json!({ "body": message.unwrap_or_default() });
    let declined = provider
        .client
        .call(Method::POST, &path, Some(&body))
        .await?;
    if json {
        return view::json(&declined);
    }
    println!("declined {id}");
    Ok(())
}

pub async fn messages(provider: &Provider<'_>, typed: &str, json: bool) -> Result<()> {
    let path = quote_path(provider, typed, "/messages").await?;
    let messages = provider.client.get(&path).await?;
    if json {
        return view::json(&messages);
    }
    for message in messages.as_array().into_iter().flatten() {
        println!(
            "{}  {}  {}",
            view::day(&message["created_at"]),
            view::state(&message["author"]),
            view::state(&message["event"]),
        );
        let body = view::clean(message["body"].as_str().unwrap_or_default());
        for line in body.lines() {
            println!("    {line}");
        }
    }
    Ok(())
}

pub async fn reply(provider: &Provider<'_>, typed: &str, text: &str, json: bool) -> Result<()> {
    let path = quote_path(provider, typed, "/messages").await?;
    let body = json!({ "body": text });
    let sent = provider
        .client
        .call(Method::POST, &path, Some(&body))
        .await?;
    if json {
        return view::json(&sent);
    }
    println!("sent");
    Ok(())
}

pub async fn revisions(provider: &Provider<'_>, typed: &str, json: bool) -> Result<()> {
    let path = quote_path(provider, typed, "/revisions").await?;
    let revisions = provider.client.get(&path).await?;
    if json {
        return view::json(&revisions);
    }
    let rows: Vec<Vec<String>> = revisions
        .as_array()
        .into_iter()
        .flatten()
        .map(|quote| {
            vec![
                view::text(&quote["revision"]),
                view::state(&quote["state"]),
                prices(&quote["prices"]),
                view::day(&quote["updated_at"]),
            ]
        })
        .collect();
    println!(
        "{}",
        view::table(&["revision", "state", "prices", "sent"], &rows)
    );
    Ok(())
}

pub async fn contracts(provider: &Provider<'_>, json: bool) -> Result<()> {
    let path = provider.path(CONTRACTS);
    let (rows, models) = tokio::try_join!(
        provider.client.all(&path, |page| page),
        Models::load(provider.client)
    )?;
    if json {
        return view::json(&Value::Array(rows));
    }
    if rows.is_empty() {
        println!("no reservation contracts");
        return Ok(());
    }
    let lines: Vec<Vec<String>> = rows
        .iter()
        .map(|contract| {
            vec![
                view::text(&contract["id"]),
                models.name(&contract["registry_model_id"]),
                view::state(&contract["status"]),
                start(&contract["terms"]),
                view::usd(&contract["monthly_fee_usd"]),
                view::usd(&contract["used_this_month_usd"]),
                view::text(&contract["deployment_id"]),
            ]
        })
        .collect();
    println!(
        "{}",
        view::table(
            &[
                "contract",
                "model",
                "status",
                "start",
                "month",
                "used",
                "deployment"
            ],
            &lines
        )
    );
    Ok(())
}

/// What the buyer commits each month.
fn commitment(terms: &Value) -> String {
    if !terms["monthly_spend_nanos"].is_null() {
        return format!("{}/mo", view::nanos(&terms["monthly_spend_nanos"]));
    }
    if terms["input_tokens_per_month"].is_i64() || terms["output_tokens_per_month"].is_i64() {
        let tokens = |name: &str| terms[name].as_i64().unwrap_or(0);
        return format!(
            "{} in + {} out tokens/mo",
            tokens("input_tokens_per_month"),
            tokens("output_tokens_per_month")
        );
    }
    terms["quantities"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|quantity| {
            format!(
                "{} {}/mo",
                view::text(&quantity["monthly"]),
                view::state(&quantity["billable"])
            )
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn start(terms: &Value) -> String {
    match &terms["starts_on"] {
        Value::Null => view::text(&terms["start_month"]),
        day => view::text(day),
    }
}

fn print_terms(terms: &Value) {
    println!("commits  {}", commitment(terms));
    println!(
        "term     {} months from {}",
        view::text(&terms["term_months"]),
        start(terms)
    );
    println!(
        "limits   {} requests/min, {} tokens/min",
        view::text(&terms["requests_per_minute"]),
        view::text(&terms["tokens_per_minute"])
    );
    println!(
        "uptime   {} or more",
        view::percent(&terms["min_uptime_bps"])
    );
    if !terms["max_ttft_ms"].is_null() {
        println!(
            "latency  first token in {} ms",
            view::text(&terms["max_ttft_ms"])
        );
    }
    if terms["min_output_tokens_per_second"].as_i64().unwrap_or(0) > 0 {
        println!(
            "speed    {} tokens/s or more",
            view::text(&terms["min_output_tokens_per_second"])
        );
    }
    println!("soc 2    {}", view::text(&terms["soc2"]));
    let regions: Vec<String> = terms["regions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(view::text)
        .collect();
    if !regions.is_empty() {
        println!("regions  {}", regions.join(", "));
    }
}

fn prices(prices: &Value) -> String {
    let units = prices["rates"].as_array().filter(|rates| !rates.is_empty());
    if let Some(rates) = units {
        return rates
            .iter()
            .map(|rate| {
                format!(
                    "{} per {}",
                    view::nanos(&rate["nanos_per_unit"]),
                    view::state(&rate["billable"])
                )
            })
            .collect::<Vec<_>>()
            .join(" + ");
    }
    if prices.is_null() {
        return "-".into();
    }
    let mut shown = format!(
        "{} in, {} out",
        view::usd(&prices["input_usd_per_mtok"]),
        view::usd(&prices["output_usd_per_mtok"])
    );
    if !prices["cache_read_nanos_per_mtok"].is_null() {
        shown += &format!(
            ", {} cached",
            view::nanos(&prices["cache_read_nanos_per_mtok"])
        );
    }
    shown + " per 1M tokens"
}

fn print_prices(quote: &Value) {
    println!("prices   {}", prices(&quote["prices"]));
    println!("month    {}", view::usd(&quote["monthly_fee_usd"]));
}
