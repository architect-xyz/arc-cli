//! The collections of the exchange: sets of models that a request calls by
//! one name, `collection:deepseek`.

use crate::config::Settings;
use crate::ui::table;
use anyhow::{Context, Result, bail};
use console::style;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// The prefix that makes a name a collection. A workspace preset can never
/// have it, because a preset name cannot hold a colon.
pub const PREFIX: &str = "collection:";

/// How a collection is built, in the order that a list shows the groups.
pub const GROUPS: [(&str, &str); 3] = [
    ("list", "Hand-picked lists"),
    ("job", "Best for a job"),
    ("family", "Model families"),
];

/// One entry of `GET /v1/exchange/collections`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Collection {
    pub slug: String,
    /// The value to send as `model`.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub kind: String,
    /// The listed models that the collection admits now.
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub strategy: Value,
    #[serde(default)]
    pub rules: Value,
    #[serde(default)]
    pub revision: i64,
}

#[derive(Deserialize)]
struct List {
    collections: Vec<Collection>,
}

/// Reads the collections. The route is public, so no key is sent and a person
/// who has not signed in can look.
pub async fn fetch(settings: &Settings, wait: Duration) -> Result<Vec<Collection>> {
    let url = format!("{}/v1/exchange/collections", settings.base_url);
    let http = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(wait)
        .build()
        .context("cannot build the HTTP client")?;
    let response = http
        .get(&url)
        .send()
        .await
        .context("could not reach the exchange")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        bail!("the exchange refused the collection list ({status}): {body}");
    }
    Ok(response
        .json::<List>()
        .await
        .context("the exchange sent a collection list this CLI cannot read")?
        .collections)
}

/// The slug that a person typed: `deepseek` or `collection:deepseek`.
pub fn slug_of(input: &str) -> &str {
    let input = input.trim();
    input.strip_prefix(PREFIX).unwrap_or(input)
}

/// The collections of one group whose name, slug, description or models hold
/// the search words, each word in any order.
pub fn select<'a>(
    collections: &'a [Collection],
    group: Option<&str>,
    search: Option<&str>,
) -> Vec<&'a Collection> {
    let words: Vec<String> = search
        .map(|text| text.split_whitespace().map(str::to_lowercase).collect())
        .unwrap_or_default();
    collections
        .iter()
        .filter(|c| group.is_none_or(|group| c.group == group))
        .filter(|c| {
            let text = format!(
                "{} {} {} {}",
                c.name,
                c.slug,
                c.description.as_deref().unwrap_or_default(),
                c.models.join(" ")
            )
            .to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect()
}

impl Collection {
    /// The name to send. An older exchange sends no `model`, so the name is
    /// built from the slug.
    pub fn model_name(&self) -> String {
        if self.model.is_empty() {
            format!("{PREFIX}{}", self.slug)
        } else {
            self.model.clone()
        }
    }
}

/// The list: one table for each group, lists first, then jobs, then families.
pub fn listing(collections: &[&Collection]) -> String {
    let mut sections = vec![];
    for (group, title) in GROUPS {
        let rows: Vec<Vec<String>> = collections
            .iter()
            .filter(|c| c.group == group)
            .map(|c| {
                vec![
                    style(c.model_name()).bold().to_string(),
                    c.models.len().to_string(),
                    c.name.clone(),
                ]
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        sections.push(format!(
            "{}\n{}",
            style(title).bold(),
            table(&["send as", "models", "name"], &rows)
        ));
    }
    sections.join("\n\n")
}

/// How a collection ranks the offers that qualify, in words.
pub fn strategy_text(strategy: &Value) -> String {
    match strategy.get("kind").and_then(Value::as_str) {
        Some("price") | None => "cheapest offer first".to_string(),
        Some("smartest") => "highest score first".to_string(),
        Some("fastest") => "fastest offer first".to_string(),
        Some("auto") => match strategy.get("preference").and_then(Value::as_str) {
            Some(preference) => format!("chosen by Auto, {preference}"),
            None => "chosen by Auto".to_string(),
        },
        Some(other) => other.to_string(),
    }
}

/// The limits of a collection, one `name: value` line each.
pub fn rule_lines(rules: &Value) -> Vec<String> {
    let Some(map) = rules.as_object() else {
        return vec![];
    };
    map.iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| match value {
            Value::String(text) => format!("{key}: {text}"),
            other => format!("{key}: {other}"),
        })
        .collect()
}

/// One collection in full: what it is, how a call is bought, the members and
/// two ways to use the name.
pub fn detail(collection: &Collection, base_url: &str) -> String {
    let name = collection.model_name();
    let mut lines = vec![format!(
        "{}  {}",
        style(&collection.name).bold(),
        style(&name).dim()
    )];
    if let Some(text) = collection.description.as_deref().filter(|t| !t.is_empty()) {
        lines.push(text.to_string());
    }
    lines.push(String::new());
    lines.push(format!(
        "Picks the offer: {}",
        strategy_text(&collection.strategy)
    ));
    let rules = rule_lines(&collection.rules);
    if rules.is_empty() {
        lines.push("Limits: none".to_string());
    } else {
        lines.push("Limits:".to_string());
        lines.extend(rules.into_iter().map(|rule| format!("  {rule}")));
    }
    lines.push(String::new());
    lines.push(format!(
        "{} ({}):",
        style("Models").bold(),
        collection.models.len()
    ));
    if collection.models.is_empty() {
        lines.push("  none is listed now, so a call to it cannot win".to_string());
    }
    lines.extend(collection.models.iter().map(|model| format!("  {model}")));
    lines.push(String::new());
    lines.push(style("Use it").bold().to_string());
    lines.push(format!("  arc model {name}"));
    if collection.kind.is_empty() || collection.kind == "chat" {
        lines.push(format!(
            "  curl {base_url}/v1/chat/completions -H \"Authorization: Bearer $ARCHITECT_API_KEY\" \\\n    -H \"Content-Type: application/json\" \\\n    -d '{{\"model\":\"{name}\",\"messages\":[{{\"role\":\"user\",\"content\":\"hello\"}}]}}'"
        ));
    } else {
        lines.push(format!("  send \"{name}\" as the model of the request"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn collection(slug: &str, group: &str, models: &[&str]) -> Collection {
        Collection {
            slug: slug.into(),
            model: format!("{PREFIX}{slug}"),
            group: group.into(),
            name: slug.to_uppercase(),
            description: Some(format!("Every {slug} model")),
            kind: "chat".into(),
            models: models.iter().map(|m| m.to_string()).collect(),
            strategy: json!({ "kind": "price" }),
            rules: json!({}),
            revision: 1,
        }
    }

    #[test]
    fn the_listing_has_a_section_for_each_group_that_has_a_member() {
        let all = [
            collection("deepseek", "family", &["a"]),
            collection("coding", "job", &["a", "b"]),
        ];
        let text = console::strip_ansi_codes(&listing(&all.iter().collect::<Vec<_>>())).to_string();
        assert!(text.contains("Best for a job"));
        assert!(text.contains("Model families"));
        assert!(!text.contains("Hand-picked"));
        assert!(text.contains("collection:coding"));
        assert!(text.find("Best for a job") < text.find("Model families"));
    }

    #[test]
    fn a_strategy_and_its_limits_read_as_words() {
        assert_eq!(
            strategy_text(&json!({ "kind": "smartest" })),
            "highest score first"
        );
        assert_eq!(
            strategy_text(&json!({ "kind": "auto", "preference": "economy" })),
            "chosen by Auto, economy"
        );
        assert_eq!(
            rule_lines(&json!({ "ttft_ms": 800, "region_policy": ["eu"], "cap_usd": null })),
            ["region_policy: [\"eu\"]", "ttft_ms: 800"]
        );
    }

    #[test]
    fn the_detail_names_the_models_and_the_exact_name_to_send() {
        let mut one = collection("deepseek", "family", &["deepseek-v3"]);
        one.rules = json!({ "ttft_ms": 800 });
        let text = console::strip_ansi_codes(&detail(&one, "https://x.test")).to_string();
        assert!(text.contains("  deepseek-v3"));
        assert!(text.contains("arc model collection:deepseek"));
        assert!(text.contains("\"model\":\"collection:deepseek\""));
        assert!(text.contains("  ttft_ms: 800"));
    }

    #[test]
    fn an_older_exchange_without_a_model_field_gets_a_built_name() {
        let mut one = collection("deepseek", "family", &[]);
        one.model.clear();
        assert_eq!(one.model_name(), "collection:deepseek");
    }
}
