//! The providers of the workspace that the sign-in is for.

use crate::client::Client;
use crate::view;
use anyhow::{Result, bail};
use serde_json::Value;

pub const PROVIDERS: &str = "/v1/account/providers";

/// The provider that a command acts for.
pub struct Provider<'a> {
    pub client: &'a Client,
    name: String,
}

impl<'a> Provider<'a> {
    /// Uses `named`, or the only provider of the workspace.
    pub async fn pick(client: &'a Client, named: Option<String>) -> Result<Self> {
        if let Some(name) = named {
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
            if name.is_empty() || !name.chars().all(plain) {
                bail!("{name:?} is not the handle or the id of a provider");
            }
            return Ok(Self { client, name });
        }
        let owned = client.get(PROVIDERS).await?;
        let slugs: Vec<String> = owned
            .as_array()
            .into_iter()
            .flatten()
            .map(|provider| view::text(&provider["slug"]))
            .collect();
        match slugs.as_slice() {
            [one] => Ok(Self {
                client,
                name: one.clone(),
            }),
            [] => bail!(
                "the workspace {} has no provider: run `arc login --provider` and pick the workspace that owns it",
                client.workspace
            ),
            many => bail!("add --provider with one of: {}", many.join(", ")),
        }
    }

    /// The path of a resource of this provider.
    pub fn path(&self, rest: &str) -> String {
        format!("{PROVIDERS}/{}{rest}", self.name)
    }
}

pub async fn list(client: &Client, json: bool) -> Result<()> {
    let owned = client.get(PROVIDERS).await?;
    if json {
        return view::json(&owned);
    }
    let rows: Vec<Vec<String>> = owned
        .as_array()
        .into_iter()
        .flatten()
        .map(|provider| {
            vec![
                view::text(&provider["slug"]),
                view::text(&provider["display_name"]),
                standing(provider),
                if provider["reservations_enabled"] == true {
                    "on".into()
                } else {
                    "off".into()
                },
            ]
        })
        .collect();
    if rows.is_empty() {
        println!("the workspace {} has no provider", client.workspace);
        return Ok(());
    }
    println!(
        "{}",
        view::table(&["provider", "name", "status", "reservations"], &rows)
    );
    Ok(())
}

fn standing(provider: &Value) -> String {
    let status = view::state(&provider["status"]);
    if provider["paused_at"].is_null() {
        status
    } else {
        format!("{status}, paused")
    }
}
