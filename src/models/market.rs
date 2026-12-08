//! What the exchange shows about each model beyond its card: prices, cache
//! rates, speed and uptime. Both the full-screen interface and `arc model`
//! read it. It comes from the market views that need no credential, and a view
//! that fails leaves its figures empty instead of failing the screen.

use crate::config::Settings;
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

/// A market view is a refinement of the table, so a refused or failed call
/// leaves its columns empty and does not fail the screen.
async fn fetch_json<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    settings: &Settings,
    path: &str,
    key: Option<&str>,
) -> Option<T> {
    let mut request = http.get(format!("{}{path}", settings.base_url));
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    request
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()
}

#[derive(Deserialize)]
struct BookOffer {
    served_model: String,
    model_deployment: String,
    billing_schema: Schema,
    #[serde(default)]
    provider_slug: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    region: String,
    #[serde(default)]
    creator: Option<String>,
    #[serde(default)]
    byok: bool,
    #[serde(default)]
    fail_closed: bool,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    input_length_band: Option<Band>,
}

#[derive(Deserialize)]
struct Band {
    #[serde(default)]
    max: u64,
}

/// One chat offer of a model, as the book shows it to the caller. A key sees
/// the offers of its own clouds (BYOK) beside the public ones.
#[derive(Debug, Clone, PartialEq)]
pub struct OfferInfo {
    /// The handle: a filter, a pin and the deployment name match it.
    pub provider: String,
    /// The name that the provider chose to show, else the handle. A list or a
    /// picker labels the provider with it, as the web pages do.
    pub name: String,
    /// The name that a buyer addresses this offer by: `<provider>/<model>`.
    pub deployment: String,
    pub region: String,
    /// Rates in USD per million tokens.
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    /// The offer runs on one of the workspace's own clouds.
    pub byok: bool,
    /// A job that the cloud cannot serve ends. It does not move to the market.
    /// Only a cloud of the workspace's own can say so.
    pub fail_closed: bool,
}

impl OfferInfo {
    /// What a table says about the cloud behind the offer, with a leading
    /// space. Empty for a market offer.
    pub fn tag(&self) -> &'static str {
        match (self.byok, self.fail_closed) {
            (false, _) => "",
            (true, true) => " byok only",
            (true, false) => " byok→market",
        }
    }
}

#[derive(Deserialize)]
struct Schema {
    #[serde(default)]
    rate_uncached_input: Option<f64>,
    #[serde(default)]
    rate_generation: Option<f64>,
    #[serde(default)]
    rate_cache_read: Option<f64>,
    #[serde(default)]
    rate_cache_write_short: Option<f64>,
}

/// What the creator of a model charges, in USD per million tokens, from
/// `/v1/exchange/list-prices`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
struct ListRate {
    model: String,
    #[serde(default)]
    input_usd_per_mtok: Option<f64>,
    #[serde(default)]
    output_usd_per_mtok: Option<f64>,
    #[serde(default)]
    cache_read_usd_per_mtok: Option<f64>,
}

#[derive(Default, Deserialize)]
struct ListRates {
    #[serde(default)]
    prices: Vec<ListRate>,
}

/// An offer on the workspace's own cloud quotes zero, because the cloud bills
/// the buyer. A table shows the list price of the model in place of a zero.
/// The list price has no cache write rate, so that column stays empty.
fn priced_at_list(schema: &Schema, list: Option<&ListRate>) -> Schema {
    let unpriced = |rate: Option<f64>| rate.is_none_or(|r| r == 0.0);
    let pick = |rate: Option<f64>, list: Option<f64>| match (unpriced(rate), list) {
        (true, Some(list)) => Some(list),
        (true, None) => None,
        (false, _) => rate,
    };
    Schema {
        rate_uncached_input: pick(
            schema.rate_uncached_input,
            list.and_then(|l| l.input_usd_per_mtok),
        ),
        rate_generation: pick(
            schema.rate_generation,
            list.and_then(|l| l.output_usd_per_mtok),
        ),
        rate_cache_read: pick(
            schema.rate_cache_read,
            list.and_then(|l| l.cache_read_usd_per_mtok),
        ),
        rate_cache_write_short: pick(schema.rate_cache_write_short, None),
    }
}

/// The days that the uptime strip shows, oldest first.
pub const UPTIME_DAYS: usize = 3;

#[derive(Default, Deserialize)]
struct HealthSeries {
    deployments: Vec<SeriesDeployment>,
}

#[derive(Deserialize)]
struct SeriesDeployment {
    model_deployment: String,
    buckets: Vec<Bucket>,
}

/// One hour of one deployment. The exchange gives the share that was
/// answered, and not the counts.
#[derive(Deserialize)]
struct Bucket {
    start: String,
    uptime: f64,
}

/// The probes of a model, for each day. A day is 24 hourly buckets counted
/// back from the hour of `now`, as on the web page. Each measured hour has the
/// same weight.
#[derive(Default)]
pub struct MarketStat {
    /// The lowest rates across offers, in USD per million tokens.
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    /// Median generated tokens per second, weighted by the jobs behind each
    /// provider's median.
    pub throughput: Option<f64>,
    /// The chat offers of the model, cheapest output first.
    pub offers: Vec<OfferInfo>,
    /// The longest input of any chat offer, in tokens.
    pub window: u64,
    pub creator: Option<String>,
    /// The figures of one deployment of a workspace's own cloud, which a model
    /// list names by its symbol (`byok-<cloud>/<model>`). It is no model of the
    /// market, so a screen that lists models leaves it out.
    pub exact: bool,
    /// The measured hours of each day, and the sum of their up shares.
    days: [(i64, f64); UPTIME_DAYS],
}

#[derive(Deserialize)]
struct Speed {
    served_model: String,
    median_tokens_per_sec: f64,
    samples: i64,
}

impl MarketStat {
    pub fn uptime(&self) -> Option<f64> {
        let (hours, up) = self
            .days
            .iter()
            .fold((0, 0.0), |(h, u), (day_h, day_u)| (h + day_h, u + day_u));
        (hours > 0).then(|| up / hours as f64)
    }

    pub fn day_uptime(&self) -> [Option<f64>; UPTIME_DAYS] {
        self.days.map(|(h, u)| (h > 0).then(|| u / h as f64))
    }
}

fn lowest(current: Option<f64>, rate: Option<f64>) -> Option<f64> {
    match (current, rate) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Seconds since the epoch of an RFC 3339 time in UTC, such as
/// `2026-10-19T04:00:00Z`. The series always sends this form.
fn epoch_secs(text: &str) -> Option<i64> {
    let field = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (field(0, 4)?, field(5, 7)?, field(8, 10)?);
    let (hour, minute, second) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Folds the book, the speeds and the probe series into one entry for each served model.
/// Only probes count toward uptime, because they cover the whole book while
/// live jobs cover only the offers that won.
fn market_stats(
    book: Vec<BookOffer>,
    health: HealthSeries,
    speeds: Vec<Speed>,
    lists: ListRates,
    now: i64,
) -> std::collections::HashMap<String, MarketStat> {
    let lists: HashMap<String, ListRate> = lists
        .prices
        .into_iter()
        .map(|rate| (rate.model.clone(), rate))
        .collect();
    let mut stats: std::collections::HashMap<String, MarketStat> = Default::default();
    let mut served: std::collections::HashMap<String, String> = Default::default();
    let mut exact: Vec<(String, OfferInfo, u64, Option<String>)> = vec![];
    for mut offer in book {
        if offer.byok || offer.provider_slug.starts_with("byok-") {
            offer.billing_schema =
                priced_at_list(&offer.billing_schema, lists.get(&offer.served_model));
        }
        let stat = stats.entry(offer.served_model.clone()).or_default();
        stat.input = lowest(stat.input, offer.billing_schema.rate_uncached_input);
        stat.output = lowest(stat.output, offer.billing_schema.rate_generation);
        stat.cache_read = lowest(stat.cache_read, offer.billing_schema.rate_cache_read);
        stat.cache_write = lowest(
            stat.cache_write,
            offer.billing_schema.rate_cache_write_short,
        );
        if offer.kind.as_deref().is_none_or(|kind| kind == "chat") {
            stat.window = stat
                .window
                .max(offer.input_length_band.map_or(0, |band| band.max));
            if stat.creator.is_none() {
                stat.creator = offer.creator.clone();
            }
            let schema = &offer.billing_schema;
            // The exchange seats the clouds of a workspace under one shared
            // provider per upstream, and no seller may take such a handle.
            let byok = offer.byok || offer.provider_slug.starts_with("byok-");
            let info = OfferInfo {
                deployment: if offer.model_deployment.is_empty() {
                    format!("{}/{}", offer.provider_slug, offer.served_model)
                } else {
                    offer.model_deployment.clone()
                },
                name: offer
                    .display_name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| offer.provider_slug.clone()),
                provider: offer.provider_slug,
                region: offer.region,
                input: schema.rate_uncached_input,
                output: schema.rate_generation,
                cache_read: schema.rate_cache_read,
                cache_write: schema.rate_cache_write_short,
                byok,
                fail_closed: offer.fail_closed,
            };
            if byok {
                exact.push((
                    offer.model_deployment.clone(),
                    info.clone(),
                    stat.window,
                    stat.creator.clone(),
                ));
            }
            stat.offers.push(info);
        }
        served.insert(offer.model_deployment, offer.served_model);
    }
    for (symbol, info, window, creator) in exact {
        let own = stats.entry(symbol).or_default();
        own.exact = true;
        own.input = info.input;
        own.output = info.output;
        own.cache_read = info.cache_read;
        own.cache_write = info.cache_write;
        own.window = window;
        own.creator = creator;
        own.offers = vec![info];
    }
    for stat in stats.values_mut() {
        stat.offers.sort_by(|a, b| {
            let price = |o: &OfferInfo| o.output.unwrap_or(f64::MAX);
            price(a)
                .total_cmp(&price(b))
                .then_with(|| a.provider.cmp(&b.provider))
        });
    }
    let mut weighed: HashMap<String, (f64, i64)> = HashMap::new();
    for speed in speeds.into_iter().filter(|s| s.samples > 0) {
        let sum = weighed.entry(speed.served_model).or_default();
        sum.0 += speed.median_tokens_per_sec * speed.samples as f64;
        sum.1 += speed.samples;
    }
    for (model, (total, samples)) in weighed {
        if let Some(stat) = stats.get_mut(&model) {
            stat.throughput = Some(total / samples as f64);
        }
    }
    let this_hour = now.div_euclid(3_600);
    for deployment in health.deployments {
        let Some(stat) = served
            .get(&deployment.model_deployment)
            .and_then(|model| stats.get_mut(model))
        else {
            continue;
        };
        for bucket in deployment.buckets {
            let Some(start) = epoch_secs(&bucket.start) else {
                continue;
            };
            let age = this_hour - start.div_euclid(3_600);
            if age < 0 {
                continue;
            }
            let Some(day) = UPTIME_DAYS.checked_sub(1 + (age / 24) as usize) else {
                continue;
            };
            stat.days[day].0 += 1;
            stat.days[day].1 += bucket.uptime;
        }
    }
    stats
}

/// The figures for each served model. A view that fails leaves its figures
/// empty. The book is read with the saved key, so it also lists the offers of
/// the workspace's own clouds, which no anonymous view shows.
pub async fn fetch(settings: &Settings) -> HashMap<String, MarketStat> {
    let Ok(http) = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .build()
    else {
        return HashMap::new();
    };
    let key = settings.api_key.as_deref();
    let (book, health, speeds, lists) = tokio::join!(
        fetch_json::<Vec<BookOffer>>(&http, settings, "/v1/exchange/book", key),
        fetch_json::<HealthSeries>(
            &http,
            settings,
            "/v1/exchange/health/series?all=true&days=3",
            None
        ),
        fetch_json::<Vec<Speed>>(&http, settings, "/v1/exchange/throughput", None),
        fetch_json::<ListRates>(&http, settings, "/v1/exchange/list-prices", None),
    );
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    market_stats(
        book.unwrap_or_default(),
        health.unwrap_or_default(),
        speeds.unwrap_or_default(),
        lists.unwrap_or_default(),
        now,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_and_the_probes_give_cache_rates_and_uptime_for_each_model() {
        let book: Vec<BookOffer> = serde_json::from_value(serde_json::json!([
            {"served_model": "m", "model_deployment": "a/m",
             "billing_schema": {"rate_uncached_input": 1.0, "rate_generation": 4.0, "rate_cache_read": 0.2, "rate_cache_write_short": 1.0}},
            {"served_model": "m", "model_deployment": "b/m",
             "billing_schema": {"rate_cache_read": 0.1, "rate_cache_write_short": null}},
        ]))
        .unwrap();
        // The first bucket is 55 hours old and the second is from this hour.
        let health: HealthSeries = serde_json::from_value(serde_json::json!({"deployments": [
            {"model_deployment": "a/m", "buckets": [
                {"start": "1970-01-04T20:00:00Z", "uptime": 0.9}]},
            {"model_deployment": "b/m", "buckets": [
                {"start": "1970-01-07T03:00:00Z", "uptime": 1.0}]},
        ]}))
        .unwrap();
        let speeds: Vec<Speed> = serde_json::from_value(serde_json::json!([
            {"served_model": "m", "median_tokens_per_sec": 100.0, "samples": 3},
            {"served_model": "m", "median_tokens_per_sec": 200.0, "samples": 1},
        ]))
        .unwrap();
        let stat = &market_stats(
            book,
            health,
            speeds,
            ListRates::default(),
            6 * 86_400 + 3 * 3_600,
        )["m"];
        assert_eq!(stat.throughput, Some(125.0));
        assert_eq!((stat.input, stat.output), (Some(1.0), Some(4.0)));
        assert_eq!(stat.cache_read, Some(0.1));
        assert_eq!(stat.cache_write, Some(1.0));
        assert_eq!(stat.day_uptime(), [Some(0.9), None, Some(1.0)]);
        assert_eq!(stat.uptime(), Some(0.95));
        assert_eq!(
            epoch_secs("1970-01-05T04:00:00Z"),
            Some(4 * 86_400 + 4 * 3_600)
        );
    }

    #[test]
    fn an_offer_on_my_own_cloud_has_its_own_figures_under_its_symbol() {
        let book: Vec<BookOffer> = serde_json::from_value(serde_json::json!([
            {"served_model": "claude-opus-5-5", "model_deployment": "acme/claude-opus-5-5",
             "provider_slug": "acme", "display_name": "Acme AI", "kind": "chat",
             "billing_schema": {"rate_generation": 25.0}},
            {"served_model": "claude-opus-5-5", "model_deployment": "byok-anthropic/claude-opus-5-5",
             "provider_slug": "byok-anthropic", "kind": "chat", "fail_closed": true,
             "input_length_band": {"min": 0, "max": 1000000},
             "billing_schema": {"rate_uncached_input": 5.0, "rate_generation": 20.0}},
        ]))
        .unwrap();
        let stats = market_stats(
            book,
            HealthSeries::default(),
            vec![],
            ListRates::default(),
            0,
        );
        let model = &stats["claude-opus-5-5"];
        assert!(!model.exact);
        assert_eq!(model.offers.len(), 2);
        assert_eq!(
            model.offers[0].tag(),
            " byok only",
            "the cheaper offer is first"
        );
        let own = &stats["byok-anthropic/claude-opus-5-5"];
        assert!(own.exact);
        assert_eq!((own.input, own.output), (Some(5.0), Some(20.0)));
        assert_eq!(own.window, 1_000_000);
        assert_eq!(model.offers[1].tag(), "");
        assert_eq!(
            (
                model.offers[1].name.as_str(),
                model.offers[1].provider.as_str()
            ),
            ("Acme AI", "acme"),
            "a list shows the display name and keeps the handle as the key"
        );
        assert_eq!(model.offers[0].name, "byok-anthropic");
    }

    #[test]
    fn an_offer_on_my_own_cloud_shows_the_list_price_of_the_model_in_place_of_zero() {
        let book: Vec<BookOffer> = serde_json::from_value(serde_json::json!([
            {"served_model": "m", "model_deployment": "byok-anthropic/m",
             "provider_slug": "byok-anthropic", "kind": "chat",
             "billing_schema": {"rate_uncached_input": 0.0, "rate_generation": 0.0,
                                "rate_cache_read": 0.0, "rate_cache_write_short": 0.0}},
            {"served_model": "other", "model_deployment": "byok-anthropic/other",
             "provider_slug": "byok-anthropic", "kind": "chat",
             "billing_schema": {"rate_generation": 0.0}},
        ]))
        .unwrap();
        let lists: ListRates = serde_json::from_value(serde_json::json!({"prices": [
            {"model": "m", "input_usd_per_mtok": 5.0, "output_usd_per_mtok": 25.0,
             "cache_read_usd_per_mtok": 0.5}
        ]}))
        .unwrap();
        let stats = market_stats(book, HealthSeries::default(), vec![], lists, 0);
        let offer = &stats["m"].offers[0];
        assert_eq!(
            (
                offer.input,
                offer.output,
                offer.cache_read,
                offer.cache_write
            ),
            (Some(5.0), Some(25.0), Some(0.5), None)
        );
        assert_eq!(stats["m"].output, Some(25.0));
        assert_eq!(stats["byok-anthropic/m"].output, Some(25.0));
        assert_eq!(stats["other"].output, None, "no list price, no figure");
    }
}
