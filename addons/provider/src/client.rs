//! The client of the account gateway. `arc` gives this program the address and
//! the token in its environment.

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

const PROTOCOL: &str = "2";
const PAGE: &str = "100";

pub struct Client {
    http: reqwest::Client,
    origin: String,
    token: String,
    /// The workspace that owns the providers.
    pub workspace: String,
}

/// One page of a list, and the cursor of the next page.
struct Page {
    body: Value,
    next: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
    error: RefusalBody,
}

#[derive(Deserialize)]
struct RefusalBody {
    code: String,
    message: String,
}

impl Client {
    pub fn from_env() -> Result<Self> {
        let var = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        match var("INFERENCE_ADDON_PROTOCOL").as_deref() {
            Some(PROTOCOL) => {}
            Some(_) => bail!("this add-on does not work with your arc: run `arc update`"),
            None => bail!("start this program with `arc provider`"),
        }
        let token = var("INFERENCE_PROVIDER_TOKEN")
            .context("not signed in as a provider: run `arc login --provider`")?;
        let origin = var("INFERENCE_ACCOUNT_URL")
            .context("the account gateway is not known: set INFERENCE_ACCOUNT_URL")?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("arc-provider/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .context("cannot build the HTTP client")?;
        Ok(Self {
            http,
            origin: origin.trim_end_matches('/').to_string(),
            token,
            workspace: var("INFERENCE_WORKSPACE").unwrap_or_default(),
        })
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        self.send(Method::GET, path, &[], None)
            .await
            .map(|page| page.body)
    }

    pub async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        self.send(method, path, &[], body)
            .await
            .map(|page| page.body)
    }

    /// Reads each page of a list. `items` takes the rows out of a page.
    pub async fn all(&self, path: &str, items: fn(Value) -> Value) -> Result<Vec<Value>> {
        let mut rows = vec![];
        let mut before: Option<String> = None;
        loop {
            let mut query = vec![("limit", PAGE)];
            if let Some(cursor) = &before {
                query.push(("before", cursor));
            }
            let page = self.send(Method::GET, path, &query, None).await?;
            let Value::Array(more) = items(page.body) else {
                bail!("the account gateway sent a list that this version cannot read");
            };
            rows.extend(more);
            if page.next.is_none() || page.next == before {
                return Ok(rows);
            }
            before = page.next;
        }
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Page> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.origin))
            .query(query)
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request
            .send()
            .await
            .context("could not reach the account gateway")?;
        let status = response.status();
        let next = response
            .headers()
            .get("x-next-cursor")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let text = response
            .text()
            .await
            .context("could not read the answer of the account gateway")?;
        if !status.is_success() {
            return Err(refused(status, &text));
        }
        let body = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).context("the account gateway did not send JSON")?
        };
        Ok(Page { body, next })
    }
}

fn refused(status: StatusCode, text: &str) -> anyhow::Error {
    let Ok(Refusal { error }) = serde_json::from_str(text) else {
        return anyhow!("the account gateway answered {status}");
    };
    match error.code.as_str() {
        "insufficient_scope" => anyhow!(
            "your provider sign-in does not allow this: run `arc login --provider` and approve it again"
        ),
        "invalid_cli_token" => {
            anyhow!("your provider sign-in ended: run `arc login --provider`")
        }
        code => anyhow!("{} ({code})", crate::view::clean(&error.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_states_the_protocol_that_the_client_speaks() {
        let manifest = include_str!("../Cargo.toml");
        assert!(manifest.contains(&format!(
            "[package.metadata.addon]\nprotocol = {PROTOCOL}\n"
        )));
    }
}
