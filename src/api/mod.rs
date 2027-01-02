//! Calls to the account gateway and the exchange.
//!
//! The account gateway is a separate service from the router. A CLI token is
//! not an API key: it works on the routes that accept it (balance, usage, and
//! with the `keys` scope, API keys) and on the device flow that gets it. An API
//! key places jobs on the router and reads its receipts.

mod account;
mod exchange;
mod types;

pub use account::Account;
use anyhow::{Context, Result, anyhow};
pub use exchange::Exchange;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
pub use types::*;

/// What the token may do. The gateway checks the scope of the token on every route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Read,
    Write,
    Keys,
    Projects,
    Provider,
    #[serde(rename = "provider_manage")]
    ProviderManage,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Keys => "keys",
            Self::Projects => "projects",
            Self::Provider => "provider",
            Self::ProviderManage => "provider_manage",
        }
    }
}

/// The gateway refused the call. `code` is the gateway's error code.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} ({}, HTTP {})",
            self.message,
            self.code,
            self.status.as_u16()
        )
    }
}

impl std::error::Error for ApiError {}

/// `https://router.example.com` has its account gateway at
/// `https://gateway.example.com`. Any other host has no derived address.
pub fn derive_account_url(base_url: &str) -> Option<String> {
    let (scheme, host) = base_url.split_once("://")?;
    Some(format!(
        "{scheme}://gateway.{}",
        host.strip_prefix("router.")?
    ))
}

/// The web application, by the same rule: `https://router.<domain>` has the
/// application at `https://<domain>`.
pub fn derive_app_url(base_url: &str) -> Option<String> {
    let (scheme, host) = base_url.split_once("://")?;
    Some(format!("{scheme}://{}", host.strip_prefix("router.")?))
}

/// Reduces an address to scheme and host: no trailing `/`, no `/v1`.
pub fn normalize_origin(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| anyhow!("{raw:?} must start with https:// or http://"))?;
    if rest.is_empty() || rest.contains(char::is_whitespace) {
        anyhow::bail!("{raw:?} has no host");
    }
    Ok(trimmed.to_string())
}

async fn send<T: DeserializeOwned>(request: reqwest::RequestBuilder, whom: &str) -> Result<T> {
    let response = request
        .send()
        .await
        .with_context(|| format!("could not reach {whom}"))?;
    if !response.status().is_success() {
        return Err(refusal(response).await);
    }
    response
        .json()
        .await
        .with_context(|| format!("{whom} sent a reply this CLI cannot read"))
}

async fn refusal(response: reqwest::Response) -> anyhow::Error {
    #[derive(Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(Deserialize)]
    struct Detail {
        #[serde(default)]
        code: String,
        #[serde(default)]
        message: String,
    }
    let status = response.status();
    let (code, message) = match response.json::<Body>().await {
        Ok(body) => (body.error.code, body.error.message),
        Err(_) => (
            "unknown".to_string(),
            status
                .canonical_reason()
                .unwrap_or("request failed")
                .to_string(),
        ),
    };
    anyhow::Error::new(ApiError {
        status,
        code,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_loses_its_slash_and_its_v1() {
        for raw in [
            "https://x.test",
            "https://x.test/",
            "https://x.test/v1",
            "https://x.test/v1/",
        ] {
            assert_eq!(normalize_origin(raw).unwrap(), "https://x.test", "{raw}");
        }
        assert!(normalize_origin("x.test").is_err());
        assert!(normalize_origin("https://").is_err());
    }
}
