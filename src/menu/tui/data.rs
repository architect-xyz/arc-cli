//! What the full-screen interface loads in the background. Each load runs on
//! its own task and sends one message, so a slow call never freezes the screen.

use super::eligibility::KeyGuardrails;
use crate::api::{Account, Balance, Exchange, JobSummary, Key, Usage};
use crate::commands::{DEFAULT_JOB_DAYS, explain};
use crate::config::Settings;
use crate::models::{
    self, Facets,
    market::{self, OfferInfo, UPTIME_DAYS},
};
use crate::session;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

/// A value that is on its way, has arrived, or failed.
#[derive(Debug, Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub fn set(&mut self, result: Result<T, String>) {
        *self = match result {
            Ok(value) => Self::Ready(value),
            Err(message) => Self::Failed(message),
        };
    }
}

/// One row of the model table.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRow {
    pub id: String,
    /// `router` for a router model or a preset, `model` for the rest.
    pub kind: &'static str,
    pub window: u64,
    /// The lowest generation rate across offers, in USD per million tokens.
    pub out_price: Option<f64>,
    /// The lowest cache read and cache write rates across offers, in USD per
    /// million tokens. Absent where no offer quotes one.
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    /// The share of recent probes that found a deployment of the model up.
    pub uptime: Option<f64>,
    /// The same, for each of the last days, oldest first.
    pub uptime_days: [Option<f64>; UPTIME_DAYS],
    pub score: Option<f64>,
    pub providers: u32,
    pub offers: u32,
    pub maker: Option<String>,
    /// The creator id that a guardrail rule names, such as `zhipuai` for Zhipu.
    pub creator: Option<String>,
    /// Each chat offer of the model, cheapest first. Empty when the book
    /// could not be read.
    pub offer_list: Vec<OfferInfo>,
    /// Some offer of the model runs on the workspace's own cloud.
    pub byok: bool,
    /// For a row of one offer in the flat view: the model it belongs to.
    pub parent: Option<String>,
}

/// What a filter says about one offer, read from the query. The exchange keeps
/// a model that has one offer that passes, so the flat view, which has a row
/// for each offer, checks the offers itself.
#[derive(Debug, Default, PartialEq)]
pub struct OfferFilter {
    providers: Vec<String>,
    byok: Option<bool>,
}

impl OfferFilter {
    pub fn from_query(query: &str) -> Self {
        let values = crate::models::filter::parse(query);
        Self {
            providers: values
                .get("provider")
                .map(|v| {
                    v.split(',')
                        .map(|p| p.trim().to_lowercase())
                        .filter(|p| !p.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            byok: values.get("byok").and_then(|v| v.parse().ok()),
        }
    }

    pub fn admits(&self, offer: &OfferInfo) -> bool {
        let provider = offer.provider.to_lowercase();
        (self.providers.is_empty() || self.providers.iter().any(|p| glob(p, &provider)))
            && self.byok.is_none_or(|want| want == offer.byok)
    }
}

/// `*` matches any run of characters. Nothing else is special.
fn glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, tail)) => {
            let Some(rest) = text.strip_prefix(head) else {
                return false;
            };
            (0..=rest.len())
                .filter(|at| rest.is_char_boundary(*at))
                .any(|at| glob(tail, &rest[at..]))
        }
    }
}

impl ModelRow {
    /// Whether the row passes the filter. `listed` holds the names that the
    /// exchange lists for it. A router model or a preset always stays.
    pub fn passes(&self, listed: &std::collections::HashSet<String>, offers: &OfferFilter) -> bool {
        if self.kind != "model" {
            return true;
        }
        match &self.parent {
            Some(parent) => {
                let offer_ok = self.offer_list.iter().all(|offer| offers.admits(offer));
                offer_ok && (listed.contains(parent) || listed.contains(&self.id))
            }
            None => {
                listed.contains(&self.id)
                    || self
                        .offer_list
                        .iter()
                        .any(|offer| listed.contains(&offer.deployment))
            }
        }
    }
}

impl ModelRow {
    /// A router model or a preset, which has no offers of its own.
    pub fn router(id: String, window: u64) -> Self {
        Self {
            id,
            kind: "router",
            window,
            out_price: None,
            cache_read: None,
            cache_write: None,
            uptime: None,
            uptime_days: [None; UPTIME_DAYS],
            score: None,
            providers: 0,
            offers: 0,
            maker: None,
            creator: None,
            offer_list: vec![],
            byok: false,
            parent: None,
        }
    }
}

/// One row for each offer, named `<provider>/<model>` so that the name picks
/// the model and the provider. A model with no offer list stays one row.
pub fn flat(rows: &[ModelRow]) -> Vec<ModelRow> {
    let mut out = vec![];
    for row in rows {
        if row.offer_list.is_empty() {
            out.push(row.clone());
            continue;
        }
        for offer in &row.offer_list {
            out.push(ModelRow {
                id: offer.deployment.clone(),
                kind: row.kind,
                window: row.window,
                out_price: offer.output,
                cache_read: offer.cache_read,
                cache_write: offer.cache_write,
                uptime: row.uptime,
                uptime_days: row.uptime_days,
                score: row.score,
                providers: 1,
                offers: 1,
                maker: row.maker.clone(),
                creator: row.creator.clone(),
                offer_list: vec![offer.clone()],
                byok: offer.byok,
                parent: Some(row.id.clone()),
            });
        }
    }
    out
}

#[derive(Deserialize)]
struct Entry {
    model: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    max_input_tokens: u64,
    #[serde(default)]
    providers: u32,
    #[serde(default)]
    offer_count: u32,
    #[serde(default)]
    creator: Option<String>,
    #[serde(default)]
    creator_name: Option<String>,
    #[serde(default)]
    rate_generation_usd_per_mtok: Option<Range>,
    #[serde(default)]
    scores: Option<Scores>,
}

#[derive(Deserialize)]
struct Range {
    min: f64,
}

#[derive(Deserialize)]
struct Scores {
    #[serde(default)]
    intelligence: Option<Score>,
}

#[derive(Deserialize)]
struct Score {
    value: f64,
}

impl Entry {
    fn row(self) -> Option<ModelRow> {
        if self.kind.as_deref().is_some_and(|k| k != "chat") {
            return None;
        }
        Some(ModelRow {
            id: self.model,
            kind: "model",
            window: self.max_input_tokens,
            out_price: self.rate_generation_usd_per_mtok.map(|r| r.min),
            cache_read: None,
            cache_write: None,
            uptime: None,
            uptime_days: [None; UPTIME_DAYS],
            score: self.scores.and_then(|s| s.intelligence).map(|s| s.value),
            providers: self.providers,
            offers: self.offer_count,
            maker: self.creator_name,
            creator: self.creator,
            offer_list: vec![],
            byok: false,
            parent: None,
        })
    }
}

/// What to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Models,
    Balance,
    Usage(u32),
    Jobs,
    Keys,
    Guardrails,
    /// The names that the filters can take.
    Facets,
}

pub enum Msg {
    Models(Result<Vec<ModelRow>, String>),
    /// Whether the exchange runs web search. It arrives with the models.
    WebSearch(bool),
    Balance(Result<Balance, String>),
    Usage(Result<Usage, String>),
    Jobs(Result<Vec<JobSummary>, String>),
    Keys(Result<Vec<Key>, String>),
    Guardrails(Result<Box<KeyGuardrails>, String>),
    Revoked(Result<String, String>),
    Facets(Box<Facets>),
    /// How many models pass a filter. The filter comes back so that a slow
    /// answer to an older filter is not taken for the current one.
    FilterCount(Option<String>, Result<Vec<String>, String>),
}

fn text(e: anyhow::Error) -> String {
    format!("{:#}", explain(e))
}

/// Starts a load on its own task. The task owns a copy of the settings.
pub fn spawn(tx: &UnboundedSender<Msg>, settings: &Settings, want: Want) {
    let tx = tx.clone();
    let settings = settings.clone();
    tokio::spawn(async move {
        let msg = match want {
            Want::Models => {
                // The probe has its own task, so a slow exchange does not delay the list.
                let (probe, own) = (tx.clone(), settings.clone());
                tokio::spawn(async move {
                    let web = crate::models::features::web_search_available(&own).await;
                    let _ = probe.send(Msg::WebSearch(web));
                });
                Msg::Models(models_rows(&settings).await.map_err(text))
            }
            Want::Balance => {
                Msg::Balance(account(&settings, |a, t| async move { a.balance(&t).await }).await)
            }
            Want::Usage(days) => Msg::Usage(
                account(
                    &settings,
                    move |a, t| async move { a.usage(&t, days).await },
                )
                .await,
            ),
            Want::Keys => {
                Msg::Keys(account(&settings, |a, t| async move { a.list_keys(&t).await }).await)
            }
            Want::Guardrails => {
                let api_key = settings.api_key.clone();
                Msg::Guardrails(
                    account(&settings, |a, t| async move { a.guardrails(&t).await })
                        .await
                        .map(|list| Box::new(KeyGuardrails::new(list, api_key.as_deref()))),
                )
            }
            Want::Jobs => Msg::Jobs(jobs(&settings).await.map_err(text)),
            Want::Facets => Msg::Facets(Box::new(
                models::facets(&settings, Duration::from_secs(8)).await,
            )),
        };
        let _ = tx.send(msg);
    });
}

/// Lists the names that pass `query`, then reports them.
pub fn count_filter(tx: &UnboundedSender<Msg>, settings: &Settings, query: Option<String>) {
    let tx = tx.clone();
    let settings = settings.clone();
    tokio::spawn(async move {
        let count = models::fetch(&settings, query.as_deref(), Duration::from_secs(8))
            .await
            .map(|cards| cards.into_iter().map(|card| card.id).collect())
            .map_err(text);
        let _ = tx.send(Msg::FilterCount(query, count));
    });
}

/// Revokes a key, then reports which one.
pub fn revoke(tx: &UnboundedSender<Msg>, settings: &Settings, key_id: String) {
    let tx = tx.clone();
    let settings = settings.clone();
    tokio::spawn(async move {
        let id = key_id.clone();
        let result = account(&settings, move |a, t| async move {
            a.revoke_key(&t, &key_id).await
        })
        .await;
        let _ = tx.send(Msg::Revoked(result.map(|()| id)));
    });
}

async fn account<T, F, Fut>(settings: &Settings, call: F) -> Result<T, String>
where
    F: FnOnce(Account, String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    let token = settings
        .config
        .cli_token
        .clone()
        .ok_or_else(|| "not signed in".to_string())?;
    let origin = settings.account_url.as_deref().ok_or_else(|| {
        "cannot tell where the account gateway is: set INFERENCE_ACCOUNT_URL".to_string()
    })?;
    let mut account = Account::new(origin).map_err(text)?;
    if let Some(slug) = settings.config.cli_workspace.as_deref() {
        account = account.in_workspace(slug);
    }
    call(account, token).await.map_err(text)
}

async fn jobs(settings: &Settings) -> anyhow::Result<Vec<JobSummary>> {
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    let since = session::now_secs().saturating_sub(u64::from(DEFAULT_JOB_DAYS) * 86_400);
    let page = exchange
        .receipts(key, since.saturating_mul(1_000_000_000), 25, None, None)
        .await?;
    Ok(page.receipts)
}

/// The router models and presets that a tool can name, then the chat models
/// on the book with their prices and scores.
async fn models_rows(settings: &Settings) -> anyhow::Result<Vec<ModelRow>> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .build()?;
    let directory = async {
        let answer = http
            .get(format!("{}/v1/exchange/models", settings.base_url))
            .send()
            .await?
            .error_for_status()?;
        anyhow::Ok(answer.json::<Vec<Entry>>().await?)
    };
    // A person waits for all three, so they travel together. Only the directory
    // can fail the tab, and then it fails at once.
    let (entries, cards, mut stats) = tokio::try_join!(
        directory,
        async { Ok(models::fetch(settings, None, Duration::from_secs(8)).await) },
        async { Ok(market::fetch(settings).await) },
    )?;
    let mut rows: Vec<ModelRow> = vec![];
    if let Ok(cards) = cards {
        rows.extend(
            cards
                .into_iter()
                .filter(|card| card.kind() != "model")
                .map(|card| ModelRow::router(card.id, card.max_input_tokens)),
        );
    }
    rows.extend(entries.into_iter().filter_map(Entry::row).map(|mut row| {
        if let Some(stat) = stats.remove(&row.id) {
            row.cache_read = stat.cache_read;
            row.cache_write = stat.cache_write;
            row.uptime = stat.uptime();
            row.uptime_days = stat.day_uptime();
            row.byok = stat.offers.iter().any(|offer| offer.byok);
            row.offer_list = stat.offers;
        }
        row
    }));
    // The directory is public, so it leaves out the models that only the
    // workspace's own clouds sell. The book, read with the key, still has them.
    let mut own: Vec<ModelRow> = stats
        .into_iter()
        .filter(|(_, stat)| !stat.exact && !stat.offers.is_empty())
        .map(|(id, stat)| {
            let providers = stat
                .offers
                .iter()
                .map(|offer| offer.provider.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            ModelRow {
                id,
                kind: "model",
                window: stat.window,
                out_price: stat.offers.iter().find_map(|offer| offer.output),
                cache_read: stat.cache_read,
                cache_write: stat.cache_write,
                uptime: stat.uptime(),
                uptime_days: stat.day_uptime(),
                score: None,
                providers: providers as u32,
                offers: stat.offers.len() as u32,
                maker: stat.creator.clone(),
                creator: stat.creator,
                byok: stat.offers.iter().any(|offer| offer.byok),
                offer_list: stat.offers,
                parent: None,
            }
        })
        .collect();
    own.sort_by(|a, b| a.id.cmp(&b.id));
    rows.extend(own);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// An exchange that gives no answer until it holds six requests.
    async fn exchange_that_waits_for_six() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let six = std::sync::Arc::new(tokio::sync::Barrier::new(6));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let six = six.clone();
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let read = socket.read(&mut request).await.unwrap();
                    let request = String::from_utf8_lossy(&request[..read]).to_string();
                    six.wait().await;
                    let body = match request.split(' ').nth(1).unwrap() {
                        "/v1/exchange/models" => r#"[{"model": "glm-5.3"}]"#,
                        "/v1/models" => r#"{"data": []}"#,
                        "/v1/exchange/throughput" | "/v1/exchange/book" => "[]",
                        _ => "{}",
                    };
                    let reply = format!(
                        "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        origin
    }

    #[tokio::test]
    async fn the_models_tab_sends_all_its_reads_together() {
        let dir = tempfile::tempdir().unwrap();
        let config = crate::config::Config {
            api_key: Some("sk-architect-test".into()),
            base_url: Some(exchange_that_waits_for_six().await),
            ..Default::default()
        };
        let settings = Settings::resolve(config, dir.path().join("config.toml"), |_| None);
        let rows = tokio::time::timeout(Duration::from_secs(5), models_rows(&settings))
            .await
            .expect("a read waited for the answer of another read")
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "glm-5.3");
    }

    #[test]
    fn a_model_that_is_not_for_chat_is_left_out() {
        let entry: Entry = serde_json::from_value(serde_json::json!({
            "model": "flux", "kind": "image_generation",
        }))
        .unwrap();
        assert!(entry.row().is_none());
    }

    #[test]
    fn a_model_keeps_the_id_and_the_name_of_its_creator() {
        let entry: Entry = serde_json::from_value(serde_json::json!({
            "model": "glm-5.3", "creator": "zhipuai", "creator_name": "Zhipu",
        }))
        .unwrap();
        let row = entry.row().unwrap();
        assert_eq!(row.creator.as_deref(), Some("zhipuai"));
        assert_eq!(row.maker.as_deref(), Some("Zhipu"));
    }

    #[test]
    fn a_provider_filter_matches_by_glob_and_a_byok_flag_by_value() {
        let offer = |provider: &str, byok| OfferInfo {
            provider: provider.into(),
            name: provider.into(),
            deployment: format!("{provider}/m"),
            region: String::new(),
            input: None,
            output: None,
            cache_read: None,
            cache_write: None,
            byok,
            fail_closed: false,
        };
        let filter = OfferFilter::from_query("provider=byok-*,acme&byok=true");
        assert!(filter.admits(&offer("byok-anthropic", true)));
        assert!(!filter.admits(&offer("acme", false)));
        assert!(!filter.admits(&offer("rival", true)));
        assert!(OfferFilter::from_query("cost_tier=low").admits(&offer("any", false)));
    }
}
