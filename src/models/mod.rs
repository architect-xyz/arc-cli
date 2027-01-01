//! The model list of the exchange, as a tool reads it.

pub mod axis;
pub mod collections;
pub mod features;
pub mod filter;
pub mod market;
pub mod name;
pub mod picker;
pub mod wizard;

use crate::config::Settings;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The most output tokens that a tool asks for in one request. This is the
/// bound that the exchange picks for a request that sets no limit.
pub const OUTPUT_CEILING: u64 = 32_768;

/// One entry of `GET /v1/models`: the fields that a person picks by.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Card {
    pub id: String,
    /// `exact` for one model, `router` for a router model such as
    /// `architect.auto`, `preset` for a saved preset of the workspace,
    /// `collection` for a collection that every buyer can name.
    #[serde(default)]
    pub match_type: String,
    /// What the name buys. Absent means chat.
    #[serde(default, rename = "kind", skip_serializing_if = "Option::is_none")]
    pub job_kind: Option<String>,
    #[serde(default)]
    pub family: Vec<String>,
    /// The longest input a request for this name can have, in tokens.
    #[serde(default)]
    pub max_input_tokens: u64,
    /// The largest `max_tokens` that any offer for this name states.
    #[serde(default)]
    pub max_tokens: u64,
    /// What a request for this name can include, such as `tools` and
    /// `input.image`. Empty when the exchange did not say.
    #[serde(default)]
    pub supported_parameters: Vec<String>,
}

#[derive(Deserialize)]
struct List {
    data: Vec<Card>,
}

/// A saved list is used without asking the exchange for this long.
const FRESH: Duration = Duration::from_secs(60);
/// When the exchange cannot be reached, a saved list this old still answers.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

/// A tool runs during the refresh of its saved list, so nobody waits for it.
const REFRESH: Duration = Duration::from_secs(20);

/// Reads the list that a tool would read with `filter`. Router models and
/// presets come first, because a person usually wants one of them.
///
/// The list is kept on disk, so the next command in the same minute does not
/// wait for the exchange. The key is part of the cache name because presets
/// belong to a workspace.
pub async fn fetch(settings: &Settings, filter: Option<&str>, wait: Duration) -> Result<Vec<Card>> {
    let key = settings.require_key()?;
    let cache = Cache::new(settings, key, filter);
    if let Some(cards) = cache.read(FRESH) {
        return Ok(cards);
    }
    match fetch_live(settings, key, filter, wait).await {
        Ok(cards) => {
            cache.write(&cards);
            Ok(cards)
        }
        Err(e) => cache.read(STALE).ok_or(e),
    }
}

/// [`fetch`] for the launch of a tool, which must not wait for the exchange. A
/// saved list of the last day answers at once, and a new list replaces it
/// while the tool runs. When the saved list does not have each of `names`, the
/// exchange answers, because a person can name a model that is new.
pub async fn fetch_for_launch(
    settings: &Settings,
    names: &[&str],
    wait: Duration,
) -> Result<Vec<Card>> {
    let key = settings.require_key()?;
    let cache = Cache::new(settings, key, None);
    if cache.read(FRESH).is_none()
        && let Some(cards) = cache.read(STALE)
        && names.iter().all(|name| find(&cards, name).is_some())
    {
        let settings = settings.clone();
        // An error keeps the saved list, and the next launch tries again.
        tokio::spawn(async move { fetch(&settings, None, REFRESH).await.is_ok() });
        return Ok(cards);
    }
    fetch(settings, None, wait).await
}

async fn fetch_live(
    settings: &Settings,
    key: &str,
    filter: Option<&str>,
    wait: Duration,
) -> Result<Vec<Card>> {
    let query = filter.map(|f| format!("?{f}")).unwrap_or_default();
    let url = format!("{}/v1/models{query}", settings.base_url);
    let http = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(wait)
        .build()
        .context("cannot build the HTTP client")?;
    let response = http
        .get(&url)
        .bearer_auth(key)
        .send()
        .await
        .context("could not reach the exchange")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        anyhow::bail!("the exchange refused the model list ({status}): {body}");
    }
    let mut cards = response
        .json::<List>()
        .await
        .context("the exchange sent a model list this CLI cannot read")?
        .data;
    // A collection is not a model to pick or to give a tool: the exchange
    // lists hundreds, so each would bury the models. `arc collections`
    // lists them.
    drop_collections(&mut cards);
    cards.sort_by(|a, b| {
        (a.match_type == "exact")
            .cmp(&(b.match_type == "exact"))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(cards)
}

/// Removes the collection cards from a model list.
fn drop_collections(cards: &mut Vec<Card>) {
    cards.retain(|card| card.kind() != "collection");
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Unix seconds when the exchange answered.
    at: u64,
    cards: Vec<Card>,
}

/// One saved list, in `cache/` next to the config file. The file name is a
/// hash of the exchange, the key and the query, so the file holds no key and
/// two workspaces never share a list. Every failure to read or write is
/// ignored: the cache only saves time.
struct Cache {
    path: Option<PathBuf>,
}

impl Cache {
    fn new(settings: &Settings, key: &str, filter: Option<&str>) -> Self {
        let digest = Sha256::new()
            .chain_update(settings.base_url.as_bytes())
            .chain_update([0])
            .chain_update(key.as_bytes())
            .chain_update([0])
            .chain_update(filter.unwrap_or_default().as_bytes())
            .finalize();
        let name = format!("models-{}.json", hex::encode(&digest[..12]));
        Self {
            path: settings
                .path
                .parent()
                .map(|dir| dir.join("cache").join(name)),
        }
    }

    fn read(&self, max_age: Duration) -> Option<Vec<Card>> {
        self.read_at(max_age, unix_now())
    }

    fn read_at(&self, max_age: Duration, now: u64) -> Option<Vec<Card>> {
        let saved: Saved =
            serde_json::from_slice(&std::fs::read(self.path.as_ref()?).ok()?).ok()?;
        (now.saturating_sub(saved.at) <= max_age.as_secs()).then_some(saved.cards)
    }

    fn write(&self, cards: &[Card]) {
        self.write_at(cards, unix_now());
    }

    fn write_at(&self, cards: &[Card], now: u64) {
        let Some(path) = &self.path else { return };
        let Some(dir) = path.parent() else { return };
        let saved = Saved {
            at: now,
            cards: cards.to_vec(),
        };
        let Ok(text) = serde_json::to_string(&saved) else {
            return;
        };
        // Through a temporary file, so a second process never reads half a list.
        // Only the owner reads it: it names the deployments of the workspace's own clouds.
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::create_dir_all(dir).is_ok() && crate::config::write_private(&tmp, &text).is_ok()
        {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// [`fetch`], with the router models and presets that pass the part of the
/// filter they keep ([`filter::route_part`]). The exchange leaves them out of
/// a list that a price or a provider narrows, but a person still picks
/// `architect.auto` from the same list.
pub async fn fetch_with_routers(
    settings: &Settings,
    filter: Option<&str>,
    wait: Duration,
) -> Result<Vec<Card>> {
    let Some(filter) = filter else {
        return fetch(settings, None, wait).await;
    };
    let route = filter::route_part(filter);
    if route.as_deref() == Some(filter) {
        return fetch(settings, Some(filter), wait).await;
    }
    let (cards, routes) = tokio::try_join!(
        fetch(settings, Some(filter), wait),
        fetch(settings, route.as_deref(), wait)
    )?;
    let mut cards = cards;
    cards.retain(|card| card.kind() == "model");
    cards.splice(
        0..0,
        routes.into_iter().filter(|card| card.kind() != "model"),
    );
    Ok(cards)
}

/// The names that a filter can take, with how many offers carry each, most
/// first. They come from the live book, so a name here has an offer behind it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Facets {
    pub providers: Vec<(String, usize)>,
    pub creators: Vec<(String, usize)>,
    pub families: Vec<(String, usize)>,
    pub regions: Vec<(String, usize)>,
}

#[derive(Deserialize)]
struct Offer {
    #[serde(default)]
    provider_slug: String,
    #[serde(default)]
    creator: Option<String>,
    #[serde(default)]
    model_family: Option<String>,
    #[serde(default)]
    region: String,
}

impl Facets {
    fn from_offers(offers: &[Offer]) -> Self {
        fn count<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            for name in names.map(str::trim).filter(|name| !name.is_empty()) {
                *counts.entry(name.to_lowercase()).or_default() += 1;
            }
            let mut rows: Vec<(String, usize)> = counts.into_iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            rows
        }
        Self {
            providers: count(offers.iter().map(|o| o.provider_slug.as_str())),
            creators: count(offers.iter().filter_map(|o| o.creator.as_deref())),
            families: count(offers.iter().filter_map(|o| o.model_family.as_deref())),
            regions: count(offers.iter().map(|o| o.region.as_str())),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.creators.is_empty()
            && self.providers.is_empty()
            && self.families.is_empty()
            && self.regions.is_empty()
    }

    /// The suggestions for one filter key.
    pub fn of(&self, key: &str) -> &[(String, usize)] {
        match key {
            "provider" => &self.providers,
            "creator" => &self.creators,
            "family" => &self.families,
            "region" => &self.regions,
            _ => &[],
        }
    }
}

/// Reads the names from the live book. The book names providers, so it needs
/// the key. Without one that it accepts, the anonymous offers list gives
/// everything but the providers. With neither, the result is empty and the
/// caller asks for text.
pub async fn facets(settings: &Settings, wait: Duration) -> Facets {
    let http = match reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(wait)
        .build()
    {
        Ok(http) => http,
        Err(_) => return Facets::default(),
    };
    let read = |path: &'static str, key: Option<&str>| {
        let mut request = http.get(format!("{}{path}", settings.base_url));
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        async move {
            let response = request.send().await.ok()?.error_for_status().ok()?;
            response.json::<Vec<Offer>>().await.ok()
        }
    };
    if let Some(offers) = read("/v1/exchange/book", settings.api_key.as_deref()).await {
        return Facets::from_offers(&offers);
    }
    match read("/v1/exchange/offers", None).await {
        Some(offers) => Facets::from_offers(&offers),
        None => Facets::default(),
    }
}

/// A window in tokens, short: `128k`, `1M`.
pub fn tokens(count: u64) -> String {
    match count {
        0 => "—".to_string(),
        n if n >= 1_000_000 && n % 100_000 == 0 => format!("{}M", trim(n as f64 / 1e6)),
        n if n >= 1_000 => format!("{}k", n / 1_000),
        n => n.to_string(),
    }
}

fn trim(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_string)
}

impl Card {
    /// What the name stands for, in a word.
    pub fn kind(&self) -> &'static str {
        match self.match_type.as_str() {
            "router" => "router",
            "preset" => "preset",
            "collection" => "collection",
            _ => "model",
        }
    }

    /// The window of this model, or of the models behind a router model.
    pub fn window(&self) -> Option<u64> {
        (self.max_input_tokens > 0).then_some(self.max_input_tokens)
    }

    /// The output limit to set for a request, in tokens: what the offers state,
    /// and at most [`OUTPUT_CEILING`]. The ceiling is the bound that the
    /// exchange picks when a request sets none. A higher limit makes the
    /// worst-case hold of each request larger.
    pub fn output_limit(&self) -> Option<u64> {
        (self.max_tokens > 0).then_some(self.max_tokens.min(OUTPUT_CEILING))
    }

    /// Whether the name accepts a parameter. A card with no list does not
    /// say, so it counts as accepting.
    pub fn accepts(&self, parameter: &str) -> bool {
        self.supported_parameters.is_empty()
            || self.supported_parameters.iter().any(|p| p == parameter)
    }

    pub fn family(&self) -> String {
        self.family.join(", ")
    }
}

/// The card for a name as a request sends it, so `architect.auto:economy` finds
/// `architect.auto`.
pub fn find<'a>(cards: &'a [Card], name: &str) -> Option<&'a Card> {
    let name = name.trim();
    if let Some(card) = cards.iter().find(|card| card.id == name) {
        return Some(card);
    }
    let base = axis::split_suffix(name).0;
    cards.iter().find(|card| card.id == base)
}

#[cfg(test)]
mod tests {

    use super::*;

    fn card(id: &str, kind: &str, window: u64) -> Card {
        Card {
            id: id.into(),
            match_type: kind.into(),
            job_kind: None,
            family: vec![],
            max_input_tokens: window,
            max_tokens: 0,
            supported_parameters: vec![],
        }
    }

    fn settings_in(dir: &std::path::Path) -> Settings {
        Settings::resolve(
            crate::config::Config::default(),
            dir.join("config.toml"),
            |_| None,
        )
    }

    #[test]
    fn a_list_belongs_to_one_key_and_one_query() {
        let dir = tempfile::tempdir().unwrap();
        let settings = settings_in(dir.path());
        Cache::new(&settings, "a", Some("kind=text")).write_at(&[card("m", "exact", 8)], 1_000);
        assert!(
            Cache::new(&settings, "a", Some("kind=text"))
                .read_at(FRESH, 1_000)
                .is_some()
        );
        assert!(
            Cache::new(&settings, "b", Some("kind=text"))
                .read_at(FRESH, 1_000)
                .is_none()
        );
        assert!(
            Cache::new(&settings, "a", None)
                .read_at(FRESH, 1_000)
                .is_none()
        );
    }

    #[test]
    fn the_file_holds_no_key_and_a_broken_file_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(&settings_in(dir.path()), "secret-key", None);
        cache.write_at(&[], 1_000);
        let path = cache.path.clone().unwrap();
        assert!(!path.to_string_lossy().contains("secret-key"));
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("secret-key")
        );
        std::fs::write(&path, "{").unwrap();
        assert_eq!(cache.read_at(FRESH, 1_000), None);
    }

    #[test]
    fn the_list_keeps_presets_and_drops_collections_as_the_exchange_sends_them() {
        let mut cards: Vec<Card> = serde_json::from_str(
            r#"[
              {"id":"preset:fast","match_type":"preset","supported_parameters":[],"max_input_tokens":8},
              {"id":"collection:deepseek","match_type":"collection","supported_parameters":[],"max_input_tokens":8},
              {"id":"image-preset","match_type":"preset","kind":"image_generation"}
            ]"#,
        )
        .unwrap();
        drop_collections(&mut cards);
        let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["preset:fast", "image-preset"]);
        assert_eq!(cards[1].job_kind.as_deref(), Some("image_generation"));
    }

    #[test]
    fn suggestions_count_offers_and_put_the_most_first() {
        let offers: Vec<Offer> = serde_json::from_str(
            r#"[
              {"provider_slug":"acme","creator":"Meta","model_family":"llama","region":"us"},
              {"provider_slug":"rival","creator":"meta","region":"eu"},
              {"provider_slug":"acme","creator":"Qwen","model_family":"qwen","region":"us"},
              {"provider_slug":"","region":""}
            ]"#,
        )
        .unwrap();
        let facets = Facets::from_offers(&offers);
        assert_eq!(facets.providers, [("acme".into(), 2), ("rival".into(), 1)]);
        assert_eq!(facets.creators, [("meta".into(), 2), ("qwen".into(), 1)]);
        assert_eq!(facets.regions, [("us".into(), 2), ("eu".into(), 1)]);
        assert_eq!(facets.of("family").len(), 2);
        assert!(facets.of("kind").is_empty());
        assert!(Facets::default().is_empty());
    }
}
