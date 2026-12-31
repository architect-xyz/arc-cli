//! The client of the exchange, the router that places jobs. An API key
//! authenticates its calls.

use super::types::*;
use super::{normalize_origin, send};
use anyhow::{Context, Result};
use std::time::Duration;

/// Calls to the router with an API key, for the records of the account.
#[derive(Debug, Clone)]
pub struct Exchange {
    http: reqwest::Client,
    origin: String,
}

impl Exchange {
    pub fn new(origin: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .context("cannot build the HTTP client")?;
        Ok(Self {
            http,
            origin: normalize_origin(origin)?,
        })
    }

    /// Receipts since `since_ns` (unix nanoseconds), newest first. With
    /// `made_by`, only those of the requests that the key with that id made.
    /// The key needs the `read` or `spend` scope.
    pub async fn receipts(
        &self,
        key: &str,
        since_ns: u64,
        limit: u32,
        cursor: Option<&str>,
        made_by: Option<&str>,
    ) -> Result<JobPage> {
        let mut query = vec![
            ("start_timestamp_ns", since_ns.to_string()),
            ("limit", limit.to_string()),
        ];
        query.extend(cursor.map(|c| ("cursor", c.to_string())));
        query.extend(made_by.map(|id| ("key_id", id.to_string())));
        send(
            self.http
                .get(format!("{}/v1/exchange/receipts", self.origin))
                .query(&query)
                .bearer_auth(key),
            "the exchange",
        )
        .await
    }

    /// What `key` can spend, and the workspace that it spends from. A key of
    /// any grade can read this.
    pub async fn limits(&self, key: &str) -> Result<KeyLimits> {
        send(
            self.http
                .get(format!("{}/v1/exchange/limits", self.origin))
                .timeout(Duration::from_secs(5))
                .bearer_auth(key),
            "the exchange",
        )
        .await
    }

    /// A session key that `key` makes for one run of a coding agent. It has
    /// the grade of `key`, and the exchange ends it after `ttl_seconds` at the
    /// latest. The key needs the `spend` scope and no spend limit.
    pub async fn issue_session_key(
        &self,
        key: &str,
        name: &str,
        ttl_seconds: u64,
    ) -> Result<SessionKey> {
        send(
            self.http
                .post(format!("{}/v1/exchange/session-keys", self.origin))
                .timeout(Duration::from_secs(5))
                .bearer_auth(key)
                .json(&serde_json::json!({ "name": name, "ttl_seconds": ttl_seconds })),
            "the exchange",
        )
        .await
    }

    /// Revokes a session key that `key` made.
    pub async fn revoke_session_key(&self, key: &str, key_id: &str) -> Result<()> {
        let response = self
            .http
            .delete(format!("{}/v1/exchange/session-keys/{key_id}", self.origin))
            .timeout(Duration::from_secs(5))
            .bearer_auth(key)
            .send()
            .await
            .context("could not reach the exchange")?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(super::refusal(response).await)
    }

    /// Previews a purchase of `model` with the default sample. The exchange
    /// judges the name as it does for a request, and no job starts.
    pub async fn dry_run(&self, key: &str, model: &str) -> Result<serde_json::Value> {
        send(
            self.http
                .post(format!("{}/v1/exchange/dry-run", self.origin))
                .timeout(Duration::from_secs(5))
                .bearer_auth(key)
                .json(&serde_json::json!({ "model": model })),
            "the exchange",
        )
        .await
    }

    /// The whole reply, so `--json` loses nothing that the exchange adds later.
    pub async fn job(&self, key: &str, job_id: &str) -> Result<serde_json::Value> {
        send(
            self.http
                .get(format!("{}/v1/exchange/jobs/{job_id}", self.origin))
                .bearer_auth(key),
            "the exchange",
        )
        .await
    }
}
