//! `arc collections` and `arc presets`: the names that a request can
//! send as `model` and that stand for a set of models.

use crate::config::Settings;
use crate::models::collections::{self as set, Collection};
use crate::models::{self, Card};
use crate::ui::table;
use anyhow::{Result, bail};
use console::style;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(15);

/// What the `collections` command was asked for.
pub struct Collections {
    /// A collection to show in full. Without one, the command lists.
    pub show: Option<String>,
    pub group: Option<String>,
    pub search: Option<String>,
    pub json: bool,
}

/// Lists the collections, or shows one. The exchange lists them without a key.
pub async fn collections(settings: &Settings, request: Collections) -> Result<()> {
    let all = set::fetch(settings, WAIT).await?;
    if let Some(slug) = request.show {
        let slug = set::slug_of(&slug);
        let Some(found) = all.iter().find(|c| c.slug == slug) else {
            bail!(
                "no collection is named {slug}. `arc collections` lists them{}",
                near(&all, slug)
            );
        };
        if request.json {
            println!("{}", serde_json::to_string_pretty(found)?);
        } else {
            println!("{}", set::detail(found, &settings.base_url));
        }
        return Ok(());
    }
    let found = set::select(&all, request.group.as_deref(), request.search.as_deref());
    if request.json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(());
    }
    if found.is_empty() {
        println!(
            "{}",
            if all.is_empty() {
                "The exchange has no collections yet."
            } else {
                "No collection matches. Run `arc collections` to see them all."
            }
        );
        return Ok(());
    }
    println!("{}", set::listing(&found));
    println!(
        "\n{}",
        style(format!(
            "{}. Send a name as the model: `arc model {}`. Details: `arc collections show <name>`.",
            if found.len() == 1 {
                "1 collection".to_string()
            } else {
                format!("{} collections", found.len())
            },
            found[0].model_name()
        ))
        .dim()
    );
    Ok(())
}

/// A hint with the slugs that hold the word that a person typed.
fn near(all: &[Collection], slug: &str) -> String {
    let close: Vec<&str> = set::select(all, None, Some(slug))
        .into_iter()
        .take(5)
        .map(|c| c.slug.as_str())
        .collect();
    if close.is_empty() {
        String::new()
    } else {
        format!(". Close: {}", close.join(", "))
    }
}

/// What the `presets` command was asked for.
pub struct Presets {
    pub show: Option<String>,
    pub json: bool,
}

/// The presets of the workspace of the saved key. The exchange lists them in
/// the model list, and a CLI token cannot read the presets route, so the list
/// comes from there. A card holds the name, the kind and the window. It does
/// not hold the models, the strategy or the limits, which the console shows.
pub async fn presets(settings: &Settings, request: Presets) -> Result<()> {
    let cards = models::fetch(settings, None, WAIT).await?;
    let mine = presets_of(&cards);
    if let Some(slug) = request.show {
        let slug = slug.trim().strip_prefix("preset:").unwrap_or(slug.trim());
        let Some(card) = mine.iter().find(|card| slug_of(card) == slug) else {
            bail!("this workspace has no preset named {slug}. `arc presets` lists them");
        };
        if request.json {
            println!("{}", serde_json::to_string_pretty(card)?);
        } else {
            println!("{}", detail(card));
        }
        return Ok(());
    }
    if request.json {
        println!("{}", serde_json::to_string_pretty(&mine)?);
        return Ok(());
    }
    if mine.is_empty() {
        println!("This workspace has no presets. Create one in the console, on the Presets page.");
        return Ok(());
    }
    println!("{}", listing(&mine));
    println!(
        "\n{}",
        style(format!(
            "{}. Send a name as the model: `arc model {}`.",
            if mine.len() == 1 {
                "1 preset".to_string()
            } else {
                format!("{} presets", mine.len())
            },
            mine[0].id
        ))
        .dim()
    );
    Ok(())
}

/// The cards that stand for a saved preset, in name order.
fn presets_of(cards: &[Card]) -> Vec<&Card> {
    let mut mine: Vec<&Card> = cards.iter().filter(|c| c.kind() == "preset").collect();
    mine.sort_by(|a, b| a.id.cmp(&b.id));
    mine
}

/// The name of a preset without the `preset:` prefix. An older exchange lists
/// the bare name.
fn slug_of(card: &Card) -> &str {
    card.id.strip_prefix("preset:").unwrap_or(&card.id)
}

fn kind_of(card: &Card) -> &str {
    card.job_kind.as_deref().unwrap_or("chat")
}

fn listing(presets: &[&Card]) -> String {
    let rows: Vec<Vec<String>> = presets
        .iter()
        .map(|card| {
            vec![
                style(&card.id).bold().to_string(),
                kind_of(card).to_string(),
                models::tokens(card.max_input_tokens),
            ]
        })
        .collect();
    table(&["send as", "buys", "window"], &rows)
}

fn detail(card: &Card) -> String {
    [
        format!("{}  {}", style(slug_of(card)).bold(), style(&card.id).dim()),
        format!("Buys: {}", kind_of(card)),
        format!("Window: {}", models::tokens(card.max_input_tokens)),
        String::new(),
        style("The models, the strategy and the limits are on the Presets page of the console.")
            .dim()
            .to_string(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {}
