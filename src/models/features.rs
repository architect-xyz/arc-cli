//! What the exchange can do, which depends on how it is configured.

use crate::config::Settings;
use std::time::Duration;

#[derive(serde::Deserialize)]
struct Features {
    web_search: WebSearch,
}

#[derive(serde::Deserialize)]
struct WebSearch {
    available: bool,
}

/// Whether the exchange runs web search, which the `+web` suffix turns on.
///
/// An exchange with no search service key refuses the suffix, so the CLI
/// offers it only when the exchange says that it runs. An exchange that does
/// not answer, or that does not know the route, counts as one that does not.
pub async fn web_search_available(settings: &Settings) -> bool {
    let Ok(http) = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(5))
        .build()
    else {
        return false;
    };
    let Ok(response) = http
        .get(format!("{}/v1/exchange/features", settings.base_url))
        .send()
        .await
    else {
        return false;
    };
    match response.error_for_status() {
        Ok(response) => response
            .json::<Features>()
            .await
            .is_ok_and(|features| features.web_search.available),
        Err(_) => false,
    }
}
