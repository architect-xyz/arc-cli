//! Deployments, listings, bulk prices and the pause of a provider.

use crate::models::Models;
use crate::money::Usd;
use crate::providers::Provider;
use crate::reservations::CONTRACTS;
use crate::rows::find;
use crate::view;
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const LISTINGS: &str = "/reservations/listings";
const BULK_PRICES: &str = "/reservations/indications";

#[derive(Subcommand)]
pub enum ListingCommand {
    /// List the listings
    List {
        /// Also list the closed listings
        #[arg(long)]
        all: bool,
    },
    /// Post a listing. A buyer can buy a size of it at once.
    Post(PostArgs),
    /// Close a listing. Contracts that buyers have stay.
    Close {
        /// The id of the listing, or the start of it
        listing: String,
        /// Close without a question
        #[arg(long, short)]
        yes: bool,
    },
}

impl Default for ListingCommand {
    fn default() -> Self {
        Self::List { all: false }
    }
}

#[derive(Args)]
pub struct PostArgs {
    /// The name or the id of the deployment that serves the buyers
    #[arg(long)]
    deployment: String,
    /// USD for 1M input tokens
    #[arg(long, value_name = "USD")]
    input: Usd,
    /// USD for 1M output tokens
    #[arg(long, value_name = "USD")]
    output: Usd,
    /// USD for 1M input tokens that the cache holds
    #[arg(long, value_name = "USD")]
    cache_read: Usd,
    /// USD for 1M tokens that a request writes to the 5-minute cache
    #[arg(long, value_name = "USD")]
    cache_write_short: Option<Usd>,
    /// USD for 1M tokens that a request writes to the 1-hour cache
    #[arg(long, value_name = "USD")]
    cache_write_long: Option<Usd>,
    /// The lowest uptime that you promise, as a percentage such as 99.9
    #[arg(long, value_name = "PERCENT", value_parser = basis_points)]
    uptime: u32,
    /// The lowest speed that you promise, in output tokens each second
    #[arg(long, value_name = "TOKENS")]
    min_speed: Option<u32>,
    /// The longest time to the first token that you promise
    #[arg(long, value_name = "MS")]
    max_ttft_ms: Option<u32>,
    /// The SOC 2 report that you have
    #[arg(long, value_enum, default_value_t = Soc2::None)]
    soc2: Soc2,
    /// The most requests each day that you sell in all sizes
    #[arg(long, value_name = "REQUESTS")]
    requests_per_day: u64,
    /// A size that a buyer can buy: `spend=100,rpd=2000,rpm=300,months=3`.
    /// Add `tpm` for the tokens each minute. Give it one time for each size.
    #[arg(long = "size", value_name = "SIZE", value_parser = size, required = true)]
    sizes: Vec<Value>,
    /// Print the listing as JSON and send nothing
    #[arg(long)]
    dry_run: bool,
    /// Post without a question
    #[arg(long, short)]
    yes: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Soc2 {
    None,
    Type1,
    Type2,
}

#[derive(Subcommand, Default)]
pub enum PriceCommand {
    /// List the bulk prices
    #[default]
    List,
    /// List a model, with a bulk price or with none
    Set {
        /// The name of the model, such as gpt-oss-120b
        model: String,
        /// USD for 1M input tokens
        #[arg(long, value_name = "USD", requires = "output")]
        input: Option<Usd>,
        /// USD for 1M output tokens
        #[arg(long, value_name = "USD", requires = "input")]
        output: Option<Usd>,
    },
    /// Take a model down
    Remove {
        /// The name of the model
        model: String,
    },
}

/// A percentage with at most two decimal places, as basis points.
fn basis_points(text: &str) -> Result<u32> {
    let text = text.trim_end_matches('%');
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let plain = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || part.len() > 2 || !plain(whole) || !plain(part) {
        bail!("{text:?} is not a percentage such as 99.9");
    }
    let bps: u32 = format!("{whole}{part:0<2}").parse()?;
    if bps > 10_000 {
        bail!("{text}% is more than 100%");
    }
    Ok(bps)
}

fn size(text: &str) -> Result<Value> {
    let mut size = Map::new();
    for field in text.split(',') {
        let (name, value) = field
            .split_once('=')
            .with_context(|| format!("{field:?} is not <name>=<value>"))?;
        let whole = || -> Result<Value> {
            let number: u32 = value
                .parse()
                .with_context(|| format!("{name} is not a whole number"))?;
            Ok(number.into())
        };
        let (key, value) = match name.trim() {
            "spend" => ("monthly_spend_nanos", value.parse::<Usd>()?.0.into()),
            "rpd" => ("requests_per_day", whole()?),
            "rpm" => ("requests_per_minute", whole()?),
            "tpm" => ("tokens_per_minute", whole()?),
            "months" => ("term_months", whole()?),
            other => bail!("{other:?} is not one of spend, rpd, rpm, tpm and months"),
        };
        if size.insert(key.into(), value).is_some() {
            bail!("{name} is there two times");
        }
    }
    for (key, name) in [
        ("monthly_spend_nanos", "spend"),
        ("requests_per_day", "rpd"),
        ("requests_per_minute", "rpm"),
        ("term_months", "months"),
    ] {
        if !size.contains_key(key) {
            bail!("the size has no {name}");
        }
    }
    Ok(Value::Object(size))
}

async fn owned_deployments(provider: &Provider<'_>) -> Result<Vec<Value>> {
    match provider.client.get(&provider.path("/models")).await? {
        Value::Array(deployments) => Ok(deployments),
        _ => bail!("the account gateway sent a list that this version cannot read"),
    }
}

/// Finds a deployment by its exact name, or by the start of its id.
fn find_deployment(deployments: Vec<Value>, typed: &str) -> Result<Value> {
    let named = deployments
        .iter()
        .position(|one| one["deployment_name"] == typed || one["model_deployment"] == typed);
    match named {
        Some(at) => Ok(deployments[at].clone()),
        None => find(deployments, |one| &one["id"], typed, "deployment"),
    }
}

pub async fn deployments(provider: &Provider<'_>, json: bool) -> Result<()> {
    let deployments = owned_deployments(provider).await?;
    if json {
        return view::json(&Value::Array(deployments));
    }
    if deployments.is_empty() {
        println!("no deployments");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = deployments
        .iter()
        .map(|one| {
            let mut state = view::state(&one["status"]);
            if !one["paused_at"].is_null() {
                state += ", paused";
            }
            if one["committed"] == true {
                state += ", serves a contract";
            }
            vec![
                view::text(&one["deployment_name"]),
                view::text(&one["model"]),
                state,
                view::text(&one["region"]),
                view::text(&one["id"]),
            ]
        })
        .collect();
    println!(
        "{}",
        view::table(&["deployment", "model", "status", "region", "id"], &rows)
    );
    Ok(())
}

pub async fn link(
    provider: &Provider<'_>,
    contract: &str,
    deployment: &str,
    yes: bool,
    json: bool,
) -> Result<()> {
    let path = provider.path(CONTRACTS);
    let (contracts, deployments) = tokio::try_join!(
        provider.client.all(&path, |page| page),
        owned_deployments(provider)
    )?;
    let contract = find(contracts, |row| &row["id"], contract, "contract")?;
    let deployment = find_deployment(deployments, deployment)?;
    let id = view::text(&contract["id"]);
    let name = view::text(&deployment["deployment_name"]);
    view::confirm(&format!("Serve contract {id} with {name}?"), yes)?;
    let linked = provider
        .client
        .call(
            Method::PUT,
            &format!("{path}/{id}/deployment"),
            Some(&json!({ "deployment_id": deployment["id"] })),
        )
        .await?;
    if json {
        return view::json(&linked);
    }
    println!("linked {name} to contract {id}");
    Ok(())
}

pub async fn listings(provider: &Provider<'_>, command: ListingCommand, json: bool) -> Result<()> {
    match command {
        ListingCommand::List { all } => list_listings(provider, all, json).await,
        ListingCommand::Post(args) => post_listing(provider, args, json).await,
        ListingCommand::Close { listing, yes } => {
            let path = provider.path(LISTINGS);
            let rows = provider.client.all(&path, |page| page).await?;
            let found = find(rows, |row| &row["id"], &listing, "listing")?;
            let id = view::text(&found["id"]);
            view::confirm(&format!("Close listing {id}?"), yes)?;
            let closed = provider
                .client
                .call(Method::POST, &format!("{path}/{id}/close"), None)
                .await?;
            if json {
                return view::json(&closed);
            }
            println!("closed {id}");
            Ok(())
        }
    }
}

async fn list_listings(provider: &Provider<'_>, all: bool, json: bool) -> Result<()> {
    let path = provider.path(LISTINGS);
    let (rows, deployments) = tokio::try_join!(
        provider.client.all(&path, |page| page),
        owned_deployments(provider)
    )?;
    let rows: Vec<Value> = rows
        .into_iter()
        .filter(|row| all || row["closed_at"].is_null())
        .collect();
    if json {
        return view::json(&Value::Array(rows));
    }
    if rows.is_empty() {
        println!("no listings");
        return Ok(());
    }
    let names: HashMap<String, String> = deployments
        .iter()
        .map(|one| (view::text(&one["id"]), view::text(&one["deployment_name"])))
        .collect();
    let lines: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let id = view::text(&row["deployment_id"]);
            let state = match (&row["closed_at"], &row["serving"]) {
                (Value::Null, Value::Bool(true)) => "open",
                (Value::Null, _) => "open, not serving",
                _ => "closed",
            };
            vec![
                view::text(&row["id"]),
                names.get(&id).cloned().unwrap_or(id),
                view::nanos(&row["rates"]["input_nanos_per_mtok"]),
                view::nanos(&row["rates"]["output_nanos_per_mtok"]),
                sizes(&row["sizes"]),
                format!(
                    "{} of {}",
                    view::text(&row["sold_requests_per_day"]),
                    view::text(&row["requests_per_day"])
                ),
                state.into(),
            ]
        })
        .collect();
    println!(
        "{}",
        view::table(
            &[
                "listing",
                "deployment",
                "input",
                "output",
                "sizes",
                "sold req/day",
                "state"
            ],
            &lines
        )
    );
    Ok(())
}

fn sizes(sizes: &Value) -> String {
    sizes
        .as_array()
        .into_iter()
        .flatten()
        .map(|size| {
            format!(
                "{}/mo for {} mo",
                view::nanos(&size["monthly_spend_nanos"]),
                view::text(&size["term_months"])
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

async fn post_listing(provider: &Provider<'_>, args: PostArgs, json: bool) -> Result<()> {
    let deployment = find_deployment(owned_deployments(provider).await?, &args.deployment)?;
    let body = listing_body(&args, &deployment["id"]);
    if args.dry_run {
        return view::json(&body);
    }
    view::confirm(
        &format!(
            "List {} at {} in, {} out per 1M tokens: {}? A buyer can buy it at once.",
            view::text(&deployment["deployment_name"]),
            args.input,
            args.output,
            sizes(&body["sizes"]),
        ),
        args.yes,
    )?;
    let posted = provider
        .client
        .call(Method::POST, &provider.path(LISTINGS), Some(&body))
        .await?;
    if json {
        return view::json(&posted);
    }
    println!("posted listing {}", view::text(&posted["id"]));
    Ok(())
}

fn listing_body(args: &PostArgs, deployment: &Value) -> Value {
    let mut rates = Map::new();
    rates.insert("input_nanos_per_mtok".into(), args.input.0.into());
    rates.insert("output_nanos_per_mtok".into(), args.output.0.into());
    rates.insert("cache_read_nanos_per_mtok".into(), args.cache_read.0.into());
    for (name, rate) in [
        ("cache_write_short_nanos_per_mtok", args.cache_write_short),
        ("cache_write_long_nanos_per_mtok", args.cache_write_long),
    ] {
        if let Some(rate) = rate {
            rates.insert(name.into(), rate.0.into());
        }
    }
    let soc2 = match args.soc2 {
        Soc2::None => "none",
        Soc2::Type1 => "type1",
        Soc2::Type2 => "type2",
    };
    let mut body = json!({
        "deployment_id": deployment,
        "rates": rates,
        "min_uptime_bps": args.uptime,
        "soc2": soc2,
        "requests_per_day": args.requests_per_day,
        "sizes": args.sizes,
    });
    if let Some(speed) = args.min_speed {
        body["min_output_tokens_per_second"] = speed.into();
    }
    if let Some(ms) = args.max_ttft_ms {
        body["max_ttft_ms"] = ms.into();
    }
    body
}

pub async fn bulk_prices(provider: &Provider<'_>, command: PriceCommand, json: bool) -> Result<()> {
    let client = provider.client;
    let models = Models::load(client).await?;
    let path = provider.path(BULK_PRICES);
    match command {
        PriceCommand::List => {
            let listed = client.get(&path).await?;
            if json {
                return view::json(&listed);
            }
            let rows: Vec<Vec<String>> = listed
                .as_array()
                .into_iter()
                .flatten()
                .map(|row| {
                    vec![
                        models.name(&row["registry_model_id"]),
                        view::usd(&row["input_usd_per_mtok"]),
                        view::usd(&row["output_usd_per_mtok"]),
                        view::day(&row["priced_at"]),
                    ]
                })
                .collect();
            if rows.is_empty() {
                println!("no bulk prices");
                return Ok(());
            }
            println!(
                "{}",
                view::table(&["model", "input", "output", "priced"], &rows)
            );
        }
        PriceCommand::Set {
            model,
            input,
            output,
        } => {
            let mut body = Map::new();
            for (name, rate) in [
                ("input_usd_per_mtok", input),
                ("output_usd_per_mtok", output),
            ] {
                if let Some(rate) = rate {
                    body.insert(name.into(), rate.to_json()?);
                }
            }
            let path = format!("{path}/{}", models.id(&model)?);
            let set = client
                .call(Method::PUT, &path, Some(&Value::Object(body)))
                .await?;
            if json {
                return view::json(&set);
            }
            println!("listed {model}");
        }
        PriceCommand::Remove { model } => {
            let path = format!("{path}/{}", models.id(&model)?);
            client.call(Method::DELETE, &path, None).await?;
            if json {
                return view::json(&json!({ "removed": model }));
            }
            println!("removed {model}");
        }
    }
    Ok(())
}

pub async fn pause(provider: &Provider<'_>, yes: bool, json: bool) -> Result<()> {
    view::confirm(
        "Pause the provider? Its agent disconnects at once, and its offers leave the market until you resume.",
        yes,
    )?;
    set_paused(provider, true, json).await
}

pub async fn resume(provider: &Provider<'_>, json: bool) -> Result<()> {
    set_paused(provider, false, json).await
}

async fn set_paused(provider: &Provider<'_>, paused: bool, json: bool) -> Result<()> {
    let changed = provider
        .client
        .call(
            Method::POST,
            &provider.path("/pause"),
            Some(&json!({ "paused": paused })),
        )
        .await?;
    if json {
        return view::json(&changed);
    }
    let word = if paused { "paused" } else { "resumed" };
    println!("{word} {}", view::text(&changed["slug"]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentage_becomes_basis_points() {
        for (text, bps) in [("99.9", 9990), ("99.95%", 9995), ("100", 10_000)] {
            assert_eq!(basis_points(text).unwrap(), bps);
        }
        for bad in ["", "99.999", "-1", "101", "x"] {
            assert!(basis_points(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_size_needs_each_part_one_time() {
        assert_eq!(
            size("spend=100.5,rpd=2000,rpm=300,months=3").unwrap(),
            json!({
                "monthly_spend_nanos": 100_500_000_000_i64, "requests_per_day": 2000,
                "requests_per_minute": 300, "term_months": 3,
            })
        );
        for (bad, why) in [
            ("spend=1,rpd=1,rpm=1", "no months"),
            ("spend=1,spend=2,rpd=1,rpm=1,months=1", "two times"),
            ("spend=1,rpd=x,rpm=1,months=1", "whole number"),
            ("cost=1", "not one of"),
        ] {
            let error = size(bad).unwrap_err().to_string();
            assert!(error.contains(why), "{bad}: {error}");
        }
    }
}
