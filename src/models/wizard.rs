//! `arc model apply` with no arguments: choose the filters one at a time,
//! and see how many models pass after each change.

use crate::config::Settings;
use crate::models::filter::{self, TIERS};
use crate::models::{self, Facets};
use anyhow::Result;
use console::style;
use dialoguer::{Confirm, FuzzySelect, MultiSelect, Select, theme::ColorfulTheme};
use std::collections::BTreeMap;
use std::time::Duration;

/// How a filter is asked for. Every question is a list to pick from. A person
/// never types a value, so a typo cannot reach the saved filter.
pub(crate) enum Ask {
    /// One value, or none.
    Choice(&'static [&'static str]),
    /// Any number of values from a fixed set.
    Several(&'static [&'static str]),
    /// Any number of the values that [`filter::choices`] lists for the key.
    Closed,
    /// Names that the live book carries, with search.
    Names,
    /// One model name from the live list, with search.
    Model,
    /// On or off.
    Flag,
}

pub(crate) struct Filter {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
    pub(crate) ask: Ask,
}

pub(crate) const FILTERS: &[Filter] = &[
    Filter {
        key: "kind",
        label: "Kind of job",
        ask: Ask::Closed,
    },
    Filter {
        key: "cost_tier",
        label: "Price tier",
        ask: Ask::Choice(&TIERS),
    },
    Filter {
        key: "creator",
        label: "Creator",
        ask: Ask::Names,
    },
    Filter {
        key: "provider",
        label: "Provider",
        ask: Ask::Names,
    },
    Filter {
        key: "family",
        label: "Model family",
        ask: Ask::Names,
    },
    Filter {
        key: "min_context",
        label: "Context window of at least",
        ask: Ask::Choice(&["8k", "32k", "128k", "200k", "500k", "1m"]),
    },
    Filter {
        key: "min_score",
        label: "Intelligence score of at least",
        ask: Ask::Choice(&["20", "30", "40", "50", "60", "70"]),
    },
    Filter {
        key: "max_input_price",
        label: "Input price of at most, $ per M",
        ask: Ask::Choice(&["0.1", "0.25", "0.5", "1", "2", "5", "10"]),
    },
    Filter {
        key: "max_output_price",
        label: "Output price of at most, $ per M",
        ask: Ask::Choice(&["0.5", "1", "2", "5", "10", "20", "50"]),
    },
    Filter {
        key: "input",
        label: "Accepts",
        ask: Ask::Closed,
    },
    Filter {
        key: "output",
        label: "Produces",
        ask: Ask::Closed,
    },
    Filter {
        key: "feature",
        label: "Supports",
        ask: Ask::Several(&["tools", "reasoning", "json"]),
    },
    Filter {
        key: "region",
        label: "Region",
        ask: Ask::Names,
    },
    Filter {
        key: "listed_within_days",
        label: "Listed within the last",
        ask: Ask::Choice(&["1", "7", "30", "90"]),
    },
    Filter {
        key: "contested",
        label: "Only models with several providers",
        ask: Ask::Flag,
    },
    Filter {
        key: "byok",
        label: "Only models of my own clouds (BYOK)",
        ask: Ask::Flag,
    },
    Filter {
        key: "model",
        label: "Model",
        ask: Ask::Model,
    },
];

pub async fn run(settings: &mut Settings) -> Result<()> {
    let theme = ColorfulTheme::default();
    let mut values: BTreeMap<String, String> = settings
        .config
        .model_filter
        .as_deref()
        .map(filter::parse)
        .unwrap_or_default();
    println!(
        "{}",
        style("Choose what coding agents can see. Pick a filter to change it; esc finishes.").dim()
    );
    let wait = Duration::from_secs(8);
    let (facets, listed) = tokio::join!(
        models::facets(settings, wait),
        models::fetch(settings, None, wait)
    );
    if facets.is_empty() {
        println!(
            "{}",
            style("The live book could not be read, so provider, creator, family and region cannot be picked. Save an API key to read it.").dim()
        );
    }
    let names: Vec<String> = listed
        .map(|cards| cards.into_iter().map(|card| card.id).collect())
        .unwrap_or_default();
    show_count(settings, &values).await;
    loop {
        let mut items: Vec<String> = FILTERS
            .iter()
            .map(|f| {
                let now = values
                    .get(f.key)
                    .map_or(style("any").dim().to_string(), |v| {
                        style(v).bold().to_string()
                    });
                format!("{:<36} {now}", f.label)
            })
            .collect();
        items.push(style("Clear every filter").dim().to_string());
        items.push(style("Save and finish").green().to_string());
        let Some(choice) = Select::with_theme(&theme)
            .with_prompt("Filters")
            .items(&items)
            .default(0)
            .max_length(14)
            .interact_opt()?
        else {
            break;
        };
        if choice == FILTERS.len() {
            values.clear();
        } else if choice == FILTERS.len() + 1 {
            break;
        } else {
            let filter = &FILTERS[choice];
            let current = values.get(filter.key).cloned().unwrap_or_default();
            let next = ask(&theme, filter, &current, &facets, &names)?;
            let mut trial = values.clone();
            if next.is_empty() {
                trial.remove(filter.key);
            } else {
                trial.insert(filter.key.to_string(), next);
            }
            match query_of(&trial) {
                Ok(_) => values = trial,
                Err(e) => {
                    eprintln!("{} {e:#}", style("error:").red().bold());
                    continue;
                }
            }
        }
        show_count(settings, &values).await;
    }
    let query = query_of(&values)?;
    if query == settings.config.model_filter {
        println!("No change.");
        return Ok(());
    }
    if !Confirm::with_theme(&theme)
        .with_prompt(match &query {
            Some(query) => format!("Save {query}?"),
            None => "Remove the filter?".to_string(),
        })
        .default(true)
        .interact()?
    {
        return Ok(());
    }
    settings.config.model_filter = query.clone();
    settings.save()?;
    match query {
        Some(query) => println!(
            "{} coding agents see only the models that pass {}",
            style("✓").green().bold(),
            style(query).bold()
        ),
        None => println!("{} filter removed", style("✓").green().bold()),
    }
    Ok(())
}

fn ask(
    theme: &ColorfulTheme,
    filter: &Filter,
    current: &str,
    facets: &Facets,
    names: &[String],
) -> Result<String> {
    let prompt = filter.label;
    Ok(match &filter.ask {
        Ask::Choice(options) => {
            let mut options: Vec<&str> = options.to_vec();
            if !current.is_empty() && !options.contains(&current) {
                options.insert(0, current);
            }
            let mut items = vec!["Any".to_string()];
            items.extend(options.iter().map(|o| o.to_string()));
            let at = options
                .iter()
                .position(|o| *o == current)
                .map_or(0, |i| i + 1);
            let Some(i) = Select::with_theme(theme)
                .with_prompt(prompt)
                .items(&items)
                .default(at)
                .interact_opt()?
            else {
                return Ok(current.to_string());
            };
            if i == 0 {
                String::new()
            } else {
                options[i - 1].to_string()
            }
        }
        Ask::Several(options) => several(theme, prompt, options.to_vec(), current)?,
        Ask::Closed => several(
            theme,
            prompt,
            filter::choices(filter.key).unwrap_or_default(),
            current,
        )?,
        Ask::Names => {
            let suggestions = facets.of(filter.key);
            if suggestions.is_empty() {
                println!(
                    "{}",
                    style("The live book lists none to pick from. The saved value stays.").dim()
                );
                return Ok(current.to_string());
            }
            pick_names(theme, prompt, suggestions, current)?
        }
        Ask::Model => {
            if names.is_empty() {
                println!(
                    "{}",
                    style("The model list could not be read. The saved value stays.").dim()
                );
                return Ok(current.to_string());
            }
            let mut items = vec!["Any".to_string()];
            items.extend(names.iter().cloned());
            let at = names.iter().position(|n| n == current).map_or(0, |i| i + 1);
            match FuzzySelect::with_theme(theme)
                .with_prompt(format!("{prompt} (type to search, esc to keep)"))
                .items(&items)
                .default(at)
                .max_length(12)
                .interact_opt()?
            {
                None => current.to_string(),
                Some(0) => String::new(),
                Some(i) => items[i].clone(),
            }
        }
        Ask::Flag => {
            let on = Confirm::with_theme(theme)
                .with_prompt(prompt)
                .default(current == "true")
                .interact()?;
            if on {
                "true".to_string()
            } else {
                String::new()
            }
        }
    })
}

/// A checklist of fixed values. A saved value that is not in the list stays in it.
fn several<'a>(
    theme: &ColorfulTheme,
    prompt: &str,
    mut options: Vec<&'a str>,
    current: &'a str,
) -> Result<String> {
    let chosen: Vec<&str> = current.split(',').filter(|c| !c.is_empty()).collect();
    for saved in &chosen {
        if !options.contains(saved) {
            options.push(saved);
        }
    }
    let defaults: Vec<bool> = options.iter().map(|o| chosen.contains(o)).collect();
    let Some(picked) = MultiSelect::with_theme(theme)
        .with_prompt(format!("{prompt} (space selects, enter confirms)"))
        .items(&options)
        .defaults(&defaults)
        .interact_opt()?
    else {
        return Ok(current.to_string());
    };
    Ok(picked
        .iter()
        .map(|i| options[*i])
        .collect::<Vec<_>>()
        .join(","))
}

/// A checklist with search. Type to narrow the list, enter toggles the name
/// under the cursor, and `Done` finishes. Esc keeps the saved value.
fn pick_names(
    theme: &ColorfulTheme,
    prompt: &str,
    suggestions: &[(String, usize)],
    current: &str,
) -> Result<String> {
    let (items, mut chosen) = name_items(suggestions, current);
    let mut at = 0;
    loop {
        let mut labels = vec![format!("Done ({} selected)", chosen.len())];
        labels.extend(items.iter().map(|item| {
            let mark = if chosen.contains(&item.name) {
                "[x]"
            } else {
                "[ ]"
            };
            format!("{mark} {}", item.label())
        }));
        let Some(index) = FuzzySelect::with_theme(theme)
            .with_prompt(format!(
                "{prompt} (type to search, enter toggles, Done finishes)"
            ))
            .items(&labels)
            .default(at)
            .max_length(12)
            .interact_opt()?
        else {
            return Ok(current.to_string());
        };
        if index == 0 {
            return Ok(chosen.join(","));
        }
        at = index;
        let name = &items[index - 1].name;
        match chosen.iter().position(|c| c == name) {
            Some(i) => {
                chosen.remove(i);
            }
            None => chosen.push(name.clone()),
        }
    }
}

/// What the full-screen interface shows for one filter.
pub(crate) enum Options {
    /// A yes or no that flips with no list.
    Flag,
    /// The live book has nothing to pick from.
    Empty(&'static str),
    /// Values to pick from as `(value, label)`. `multi` lets a person pick
    /// several. A single list starts with `Any`, whose value is empty.
    List {
        items: Vec<(String, String)>,
        multi: bool,
    },
}

/// The same lists that [`ask`] shows, as data that a screen can draw.
pub(crate) fn options(
    filter: &Filter,
    current: &str,
    facets: &Facets,
    names: &[String],
) -> Options {
    let several = |options: Vec<&str>| {
        let mut options: Vec<String> = options.into_iter().map(str::to_string).collect();
        for saved in current.split(',').filter(|c| !c.is_empty()) {
            if !options.iter().any(|o| o == saved) {
                options.push(saved.to_string());
            }
        }
        Options::List {
            items: options.into_iter().map(|o| (o.clone(), o)).collect(),
            multi: true,
        }
    };
    let single = |options: Vec<String>| {
        let mut items = vec![(String::new(), "Any".to_string())];
        items.extend(options.into_iter().map(|o| (o.clone(), o)));
        Options::List {
            items,
            multi: false,
        }
    };
    match &filter.ask {
        Ask::Choice(options) => {
            let mut options: Vec<String> = options.iter().map(|o| o.to_string()).collect();
            if !current.is_empty() && !options.iter().any(|o| o == current) {
                options.insert(0, current.to_string());
            }
            single(options)
        }
        Ask::Several(options) => several(options.to_vec()),
        Ask::Closed => several(filter::choices(filter.key).unwrap_or_default()),
        Ask::Names => {
            let suggestions = facets.of(filter.key);
            if suggestions.is_empty() {
                return Options::Empty("The live book lists none to pick from.");
            }
            let (items, _) = name_items(suggestions, current);
            Options::List {
                items: items
                    .into_iter()
                    .map(|item| {
                        let label = item.label();
                        (item.name, label)
                    })
                    .collect(),
                multi: true,
            }
        }
        Ask::Model => {
            if names.is_empty() {
                return Options::Empty("The model list could not be read.");
            }
            single(names.to_vec())
        }
        Ask::Flag => Options::Flag,
    }
}

/// One suggestion in the checklist.
struct NameItem {
    name: String,
    /// Offers on the book now. Zero for a name that is saved but has none.
    offers: usize,
}

impl NameItem {
    fn label(&self) -> String {
        match self.offers {
            0 => format!("{:<28} none on the book now", self.name),
            1 => format!("{:<28} 1 offer", self.name),
            n => format!("{:<28} {n} offers", self.name),
        }
    }
}

/// The suggestions, then any saved name that the book does not carry now, so
/// that opening the list and confirming never drops a saved name. Also the
/// names that are already chosen.
fn name_items(suggestions: &[(String, usize)], current: &str) -> (Vec<NameItem>, Vec<String>) {
    let chosen: Vec<String> = current
        .split(',')
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let mut items: Vec<NameItem> = suggestions
        .iter()
        .map(|(name, offers)| NameItem {
            name: name.clone(),
            offers: *offers,
        })
        .collect();
    for name in &chosen {
        if !items.iter().any(|item| &item.name == name) {
            items.push(NameItem {
                name: name.clone(),
                offers: 0,
            });
        }
    }
    (items, chosen)
}

pub(crate) fn query_of(values: &BTreeMap<String, String>) -> Result<Option<String>> {
    let parts: Vec<String> = values.iter().map(|(k, v)| format!("{k}={v}")).collect();
    filter::normalize(&parts)
}

/// Tells how many models pass. A person with no key, or with no network, still
/// gets the wizard, without the count.
async fn show_count(settings: &Settings, values: &BTreeMap<String, String>) {
    let Ok(query) = query_of(values) else { return };
    let Ok(cards) = models::fetch(settings, query.as_deref(), Duration::from_secs(8)).await else {
        return;
    };
    let count = cards.len();
    let line = match count {
        0 => style("No model passes these filters.").yellow().to_string(),
        1 => "1 model passes.".to_string(),
        n => format!("{n} models pass."),
    };
    println!("{} {line}", style("→").color256(crate::ui::BLUE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_pass_the_check_that_a_saved_filter_passes() {
        for filter in FILTERS {
            let values: Vec<&str> = match &filter.ask {
                Ask::Choice(options) | Ask::Several(options) => options.to_vec(),
                Ask::Closed => filter::choices(filter.key).unwrap(),
                _ => continue,
            };
            for value in values {
                let part = format!("{}={value}", filter.key);
                assert!(
                    filter::normalize(std::slice::from_ref(&part)).is_ok(),
                    "{part} is refused"
                );
            }
        }
    }

    #[test]
    fn a_saved_name_stays_in_the_list_when_the_book_lost_it() {
        let suggestions = vec![("acme".to_string(), 3), ("rival".to_string(), 1)];
        let (items, chosen) = name_items(&suggestions, "Rival,gone");
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["acme", "rival", "gone"]);
        assert_eq!(chosen, ["rival", "gone"]);
        assert_eq!(items[2].offers, 0);
    }
}
