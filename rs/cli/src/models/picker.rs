//! `arc model`: list the models a tool can use, and pick the default.

use crate::commands;
use crate::config::{ModelSlot, Settings};
use crate::models::axis::{self, RANKS};
use crate::models::market::{self, MarketStat};
use crate::models::{self, Card};
use crate::ui::{interactive, table};
use anyhow::Result;
use console::{measure_text_width, style};
use dialoguer::{
    Confirm, FuzzySelect, Select,
    theme::{ColorfulTheme, Theme},
};
use fuzzy_matcher::{FuzzyMatcher, skim::SkimMatcherV2};
use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(15);
const NAME_WIDTH: usize = 38;

#[derive(Default)]
pub struct Query {
    /// The saved model that a name or a pick replaces.
    pub slot: ModelSlot,
    /// A name to save as the default. Without it, the command lists.
    pub name: Option<String>,
    /// Filters for this listing, as typed. Empty uses the saved filter.
    pub filter: Vec<String>,
    pub json: bool,
    /// Print the list even at a terminal, so the output can be searched or copied.
    pub list: bool,
    /// Ignore the saved filter and show every model.
    pub unfiltered: bool,
}

pub async fn run(settings: &mut Settings, query: Query) -> Result<()> {
    if let Some(name) = query.name {
        return commands::model_in(settings, query.slot, Some(name));
    }
    let typed = (!query.filter.is_empty()).then_some(query.filter.as_slice());
    let filter = if query.unfiltered {
        None
    } else {
        settings.model_filter(typed)?
    };
    if query.json {
        let cards = models::fetch_with_routers(settings, filter.as_deref(), WAIT).await?;
        println!("{}", serde_json::to_string_pretty(&cards)?);
        return Ok(());
    }
    let (cards, market, web) = tokio::join!(
        models::fetch_with_routers(settings, filter.as_deref(), WAIT),
        market::fetch(settings),
        models::features::web_search_available(settings),
    );
    let cards = cards?;
    if cards.is_empty() {
        println!("{}", empty_message(filter.as_deref()));
        return Ok(());
    }
    if query.list || !interactive() {
        let term = console::Term::stdout();
        let columns = if term.is_term() {
            Column::fit(term.size().1 as usize)
        } else {
            Column::ALL.to_vec()
        };
        println!("{}", listing(&cards, &market, &columns, settings.model()));
        println!("\n{}", summary(cards.len(), filter.as_deref()));
        let models = cards.iter().filter(|card| card.kind() == "model").count();
        if let Some(hint) = byok_hint(filter.as_deref(), models) {
            println!("{}", style(hint).yellow());
        }
        return Ok(());
    }
    pick(
        settings,
        query.slot,
        &cards,
        &market,
        filter.as_deref(),
        web,
    )
}

fn pick(
    settings: &mut Settings,
    slot: ModelSlot,
    cards: &[Card],
    market: &HashMap<String, MarketStat>,
    filter: Option<&str>,
    web_available: bool,
) -> Result<()> {
    println!("{}", summary(cards.len(), filter));
    let columns = Column::fit(console::Term::stderr().size().1 as usize);
    let labels: Vec<String> = cards
        .iter()
        .map(|card| label(card, market.get(&card.id), &columns))
        .collect();
    println!("{}", style(format!("  {}", header(&columns))).dim());
    let saved = settings.model_of(slot).unwrap_or_default().to_string();
    let current = cards.iter().position(|card| card.id == saved);
    let theme = PickerTheme::default();
    let mut picker = FuzzySelect::with_theme(&theme)
        .with_prompt(format!("{} (type to search, esc to cancel)", slot.label()))
        .items(&labels)
        .max_length(12);
    if let Some(index) = current {
        picker = picker.default(index);
    }
    let Some(index) = picker.interact_opt()? else {
        return Ok(());
    };
    let card = &cards[index];
    let theme = ColorfulTheme::default();
    let ranking = match ask_rank(&theme, card, &saved)? {
        Rank::Cancelled => return Ok(()),
        Rank::Default => None,
        Rank::Chosen(ranking) => Some(ranking),
    };
    let web = web_available && ask_web(&theme, card, &saved)?;
    let name = axis::with_suffix(&card.id, ranking, web);
    commands::model_in(settings, slot, Some(name))?;
    println!(
        "{}",
        style("Start a tool on it: `arc claude`, `arc codex`. Change how it ranks: `arc config`.")
            .dim()
    );
    Ok(())
}

enum Rank {
    Cancelled,
    Default,
    Chosen(&'static str),
}

/// The third question: whether the exchange searches the web for each message
/// (Beta). It adds a small fee and sends the message to a search service.
fn ask_web(theme: &ColorfulTheme, card: &Card, current: &str) -> Result<bool> {
    Ok(Confirm::with_theme(theme)
        .with_prompt("Search the web for each message? (Beta, adds a small fee)")
        .default(axis::web_default(current, &card.id))
        .interact()?)
}

/// The second question: how the offers for the chosen name compete. A ranking
/// that the name refuses is listed with the reason and picks nothing.
fn ask_rank(theme: &ColorfulTheme, card: &Card, current: &str) -> Result<Rank> {
    let single = card.kind() == "model";
    let mut items = vec!["Default  the ranking the name sets".to_string()];
    items.extend(
        RANKS
            .iter()
            .map(|rank| match axis::refusal(single, rank.id) {
                Some(why) => format!("{:<9}  not available: {why}", rank.label),
                None => format!("{:<9}  {}", rank.label, rank.text),
            }),
    );
    let (base, saved) = axis::split(current);
    let mut at = match saved {
        Some(ranking) if base == card.id => RANKS
            .iter()
            .position(|rank| rank.id == ranking)
            .map_or(0, |i| i + 1),
        _ => 0,
    };
    loop {
        let Some(index) = Select::with_theme(theme)
            .with_prompt(format!("Rank {} by (esc to cancel)", card.id))
            .items(&items)
            .default(at)
            .interact_opt()?
        else {
            return Ok(Rank::Cancelled);
        };
        let Some(rank) = index.checked_sub(1).map(|i| &RANKS[i]) else {
            return Ok(Rank::Default);
        };
        if axis::refusal(single, rank.id).is_none() {
            return Ok(Rank::Chosen(rank.id));
        }
        at = index;
    }
}

fn empty_message(filter: Option<&str>) -> String {
    match filter {
        Some(filter) => format!(
            "No model passes {}. Change it with `arc model apply`, or remove it with `arc model apply off`.",
            style(filter).bold()
        ),
        None => "The exchange lists no models yet.".to_string(),
    }
}

/// What to tell a person whose filter asks for the models of their own clouds
/// when the list holds none. The exchange shows a workspace only the clouds that
/// the workspace connected, so a key of another workspace sees none.
pub(crate) fn byok_hint(filter: Option<&str>, models: usize) -> Option<String> {
    let asks = filter.is_some_and(|f| f.split('&').any(|part| part == "byok=true"));
    (asks && models == 0).then(|| {
        "No model of your own clouds is visible to this key. Connect a cloud in the console, \
         or switch to the workspace that has one with `arc workspace use`."
            .to_string()
    })
}

fn summary(count: usize, filter: Option<&str>) -> String {
    let models = if count == 1 { "model" } else { "models" };
    match filter {
        Some(filter) => format!(
            "{count} {models} pass {}. `arc model apply` changes it.",
            style(filter).bold()
        ),
        None => format!("{count} {models}. `arc model apply` narrows the list."),
    }
}

/// A column after the name. The picker drops them from the right of this
/// list, in the reverse of its order, when the terminal is narrow.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Column {
    Kind,
    Window,
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Speed,
    Uptime,
    Family,
}

impl Column {
    const ALL: [Self; 9] = [
        Self::Kind,
        Self::Window,
        Self::Input,
        Self::Output,
        Self::CacheRead,
        Self::CacheWrite,
        Self::Speed,
        Self::Uptime,
        Self::Family,
    ];
    /// The order in which a narrow terminal loses them.
    const DROPPED: [Self; 6] = [
        Self::Family,
        Self::CacheWrite,
        Self::CacheRead,
        Self::Kind,
        Self::Speed,
        Self::Uptime,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Kind => "kind",
            Self::Window => "context",
            Self::Input => "in $/M",
            Self::Output => "out $/M",
            Self::CacheRead => "cache r",
            Self::CacheWrite => "cache w",
            Self::Speed => "tok/s",
            Self::Uptime => "uptime",
            Self::Family => "family",
        }
    }

    /// The title, aligned like the cells under it.
    fn heading(self) -> String {
        let width = self.width();
        match self {
            Self::Kind | Self::Family => self.title().to_string(),
            _ => format!("{:>width$}", self.title()),
        }
    }

    fn width(self) -> usize {
        match self {
            Self::Kind => 6,
            Self::Window => 7,
            Self::Family => 0,
            other => other.title().len().max(7),
        }
    }

    /// The columns that fit in `width` characters, with the prefix and the
    /// name.
    fn fit(width: usize) -> Vec<Self> {
        let mut shown = Self::ALL.to_vec();
        let used = |shown: &[Self]| {
            2 + NAME_WIDTH + shown.iter().map(|c| 2 + c.width().max(1)).sum::<usize>()
        };
        for drop in Self::DROPPED {
            if used(&shown) <= width {
                break;
            }
            shown.retain(|c| *c != drop);
        }
        shown
    }

    fn cell(self, card: &Card, stat: Option<&MarketStat>) -> String {
        let rate = |r: Option<f64>| r.map_or("—".to_string(), |r| format!("{r:.2}"));
        let width = self.width();
        match self {
            Self::Kind => format!("{:<width$}", card.kind()),
            Self::Window => format!("{:>width$}", models::tokens(card.max_input_tokens)),
            Self::Input => format!("{:>width$}", rate(stat.and_then(|s| s.input))),
            Self::Output => format!("{:>width$}", rate(stat.and_then(|s| s.output))),
            Self::CacheRead => format!("{:>width$}", rate(stat.and_then(|s| s.cache_read))),
            Self::CacheWrite => format!("{:>width$}", rate(stat.and_then(|s| s.cache_write))),
            Self::Speed => format!(
                "{:>width$}",
                stat.and_then(|s| s.throughput)
                    .map_or("—".to_string(), |t| format!("{t:.0}"))
            ),
            Self::Uptime => format!(
                "{:>width$}",
                stat.and_then(MarketStat::uptime)
                    .map_or("—".to_string(), |u| format!("{:.1}%", u * 100.0))
            ),
            Self::Family => card.family(),
        }
    }
}

fn header(columns: &[Column]) -> String {
    let mut line = format!("{:<NAME_WIDTH$}", "model");
    for column in columns {
        let title = column.heading();
        line += &format!("  {title:<w$}", w = column.width());
    }
    line.trim_end().to_string()
}

/// One picker line: the name, then the columns. The line is plain text:
/// `FuzzySelect` restyles it per character, which splits any escape code in
/// it. [`PickerTheme`] greys everything after the name.
fn label(card: &Card, stat: Option<&MarketStat>, columns: &[Column]) -> String {
    let name = truncate(&card.id, NAME_WIDTH);
    let pad = " ".repeat(NAME_WIDTH.saturating_sub(measure_text_width(&name)));
    let mut line = format!("{name}{pad}");
    for column in columns {
        line += &format!("  {}", column.cell(card, stat));
    }
    line.trim_end().to_string()
}

/// The look of `ColorfulTheme`, with the columns after the name in grey.
#[derive(Default)]
struct PickerTheme(ColorfulTheme);

impl Theme for PickerTheme {
    fn format_fuzzy_select_prompt(
        &self,
        f: &mut dyn fmt::Write,
        prompt: &str,
        search_term: &str,
        bytes_pos: usize,
    ) -> fmt::Result {
        self.0
            .format_fuzzy_select_prompt(f, prompt, search_term, bytes_pos)
    }

    fn format_fuzzy_select_prompt_item(
        &self,
        f: &mut dyn fmt::Write,
        text: &str,
        active: bool,
        highlight_matches: bool,
        matcher: &SkimMatcherV2,
        search_term: &str,
    ) -> fmt::Result {
        let marker = if active { "❯" } else { " " };
        let marker = if active {
            style(marker).green().to_string()
        } else {
            marker.to_string()
        };
        write!(f, "{marker} ")?;
        let hits = if highlight_matches {
            matcher
                .fuzzy_indices(text, search_term)
                .map(|(_, indices)| indices)
                .unwrap_or_default()
        } else {
            vec![]
        };
        let mut rest = String::new();
        for (at, c) in text.chars().enumerate() {
            if at >= NAME_WIDTH {
                rest.push(c);
            } else if hits.contains(&at) {
                write!(f, "{}", style(c).color256(crate::ui::BLUE).bold())?;
            } else if active {
                write!(f, "{}", style(c).color256(crate::ui::BLUE))?;
            } else {
                write!(f, "{c}")?;
            }
        }
        write!(f, "{}", style(rest).dim())
    }
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let head: String = text.chars().take(width - 1).collect();
    format!("{head}…")
}

fn listing(
    cards: &[Card],
    market: &HashMap<String, MarketStat>,
    columns: &[Column],
    current: &str,
) -> String {
    let rows: Vec<Vec<String>> = cards
        .iter()
        .map(|card| {
            let stat = market.get(&card.id);
            let mut row = vec![if card.id == current {
                format!("{} {}", style("●").color256(crate::ui::BLUE), card.id)
            } else {
                format!("  {}", card.id)
            }];
            row.extend(
                columns
                    .iter()
                    .map(|c| style(c.cell(card, stat)).dim().to_string()),
            );
            row
        })
        .collect();
    let mut titles = vec!["model".to_string()];
    titles.extend(columns.iter().map(|c| c.heading()));
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    table(&titles, &rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, kind: &str, window: u64, family: &[&str]) -> Card {
        Card {
            id: id.into(),
            match_type: kind.into(),
            job_kind: None,
            family: family.iter().map(|f| f.to_string()).collect(),
            max_input_tokens: window,
            max_tokens: 0,
            supported_parameters: vec![],
        }
    }

    #[test]
    fn a_byok_filter_with_no_model_says_what_to_do() {
        assert!(byok_hint(Some("byok=true"), 0).is_some());
        assert!(byok_hint(Some("cost_tier=low&byok=true"), 0).is_some());
        assert!(byok_hint(Some("byok=true"), 2).is_none());
        assert!(byok_hint(Some("byok=false"), 0).is_none());
        assert!(byok_hint(None, 0).is_none());
    }

    #[test]
    fn the_listing_marks_the_default_and_names_each_kind() {
        console::set_colors_enabled(false);
        let market = HashMap::from([("gpt-oss-120b".to_string(), {
            let mut stat = MarketStat::default();
            stat.input = Some(0.1);
            stat.output = Some(0.5);
            stat.throughput = Some(120.4);
            stat
        })]);
        let columns = [
            Column::Kind,
            Column::Window,
            Column::Input,
            Column::Output,
            Column::Speed,
            Column::Uptime,
        ];
        let out = listing(
            &[
                card("architect.auto", "router", 1_000_000, &[]),
                card("gpt-oss-120b", "exact", 128_000, &["gpt-oss"]),
            ],
            &market,
            &columns,
            "architect.auto",
        );
        assert_eq!(
            out,
            "MODEL             KIND    CONTEXT   IN $/M  OUT $/M    TOK/S   UPTIME\n\
             ● architect.auto  router       1M        —        —        —        —\n\
             \x20 gpt-oss-120b    model      128k     0.10     0.50      120        —"
        );
    }

    #[test]
    fn a_long_name_is_cut_to_the_column() {
        console::set_colors_enabled(false);
        let long = "x".repeat(60);
        let line = label(&card(&long, "exact", 8_000, &[]), None, &Column::ALL);
        assert!(line.starts_with(&format!("{}…", "x".repeat(NAME_WIDTH - 1))));
    }

    #[test]
    fn a_narrow_terminal_drops_the_family_first_and_the_name_never() {
        assert_eq!(Column::fit(300), Column::ALL.to_vec());
        let narrow = Column::fit(100);
        assert!(!narrow.contains(&Column::Family));
        assert!(narrow.contains(&Column::Window));
        assert_eq!(
            Column::fit(10),
            [Column::Window, Column::Input, Column::Output]
        );
    }
}
