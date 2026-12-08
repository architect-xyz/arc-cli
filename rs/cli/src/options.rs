//! `arc config`: the settings that coding agents use, the same ones as the Playground in the web application.
//!
//! A setting here applies to every tool that `arc` starts. A flag on one
//! run, such as `--model` or `--cap`, wins over it.

use crate::commands;
use crate::config::{ModelSlot, Settings, Share};
use crate::harness;
use crate::models::picker;
use crate::ui::{interactive, table, usd};
use anyhow::{Context, Result, bail};
use console::style;
use dialoguer::{MultiSelect, Select, theme::ColorfulTheme};

/// The rankings a router model takes, with what each does.
pub(crate) const RANKS: &[(&str, &str)] = &[
    ("premium", "Auto, leaning to the best score"),
    ("balanced", "Auto, score against charge"),
    ("economy", "Auto, leaning to the lowest charge"),
    ("smartest", "the highest score; needs a cap"),
    ("fastest", "the highest output speed"),
    ("cheapest", "the lowest price"),
];

const EFFORTS: &[(&str, &str)] = &[
    ("low", "a short think before answering"),
    ("medium", "more thinking, more output tokens"),
    (
        "high",
        "the most thinking; only offers that accept it compete",
    ),
];

const SESSION_KEYS: &[(&str, &str)] = &[
    ("on", "each run gets a key that ends with the run"),
    ("off", "each run gets the saved key itself"),
];

const UIS: &[(&str, &str)] = &[
    ("tui", "full screen, with panes"),
    ("classic", "one list after another, in the scrollback"),
];

pub const KEYS: &[&str] = &[
    "model",
    "subagent-model",
    "auto-mode-model",
    "rank",
    "effort",
    "cap",
    "ttft",
    "context",
    "filter",
    "rules",
    "ui",
    "claude-share",
    "session-key",
    "tool",
    "worktree.enabled",
    "worktree.base",
    "worktree.copy",
    "worktree.setup",
    "worktree.keep",
];

/// The lines of help that list the settings and the values that a setting takes.
pub fn help() -> String {
    let names = |allowed: &[(&str, &str)]| {
        allowed
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "Settings: {}.\n  rank: {}\n  effort: {}\n  ui: {}\n  claude-share: a comma list of {}, or none",
        KEYS.join(", "),
        names(RANKS),
        names(EFFORTS),
        names(UIS),
        Share::ALL.map(Share::name).join(", ")
    )
}

/// The rules that a header cannot set.
pub(crate) const NOT_IN_A_HEADER: &[&str] = &[
    "models",
    "strategy",
    "policy",
    "price_band_bps",
    "approved_models",
    "allowed_models",
];

/// Checks purchasing rules and returns them as compact JSON for a header. The
/// router checks the rules again, so this only refuses what cannot work.
pub fn rules_header(text: &str) -> Result<String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .context("rules must be JSON, such as '{\"region_policy\":[\"eu\"]}'")?;
    let Some(rules) = value.as_object().filter(|rules| !rules.is_empty()) else {
        bail!("rules must be a JSON object with at least one rule");
    };
    if let Some(key) = NOT_IN_A_HEADER.iter().find(|key| rules.contains_key(**key)) {
        bail!("`{key}` cannot be set in a header; save a preset for the models and the ranking");
    }
    let compact = value.to_string();
    if !compact.is_ascii() {
        bail!("a header holds ASCII only; write other characters as \\uXXXX");
    }
    Ok(compact)
}

/// Reads a window: `200k`, `1m`, `1000000`.
pub fn parse_tokens(text: &str) -> Result<u64> {
    let lower = text.trim().to_lowercase();
    let (digits, scale) = match lower.chars().last() {
        Some('k') => (&lower[..lower.len() - 1], 1_000.0),
        Some('m') => (&lower[..lower.len() - 1], 1_000_000.0),
        _ => (lower.as_str(), 1.0),
    };
    let value: f64 = digits
        .parse()
        .with_context(|| format!("`{text}` is not a number of tokens; write `200k` or `1m`"))?;
    let tokens = (value * scale).round();
    if !tokens.is_finite() || tokens < 1_000.0 {
        bail!("a window below 1k tokens is too small to work in");
    }
    Ok(tokens as u64)
}

fn choose(name: &str, value: &str, allowed: &[(&str, &str)]) -> Result<String> {
    let value = value.trim().to_lowercase();
    if allowed.iter().any(|(known, _)| *known == value) {
        return Ok(value);
    }
    let names: Vec<&str> = allowed.iter().map(|(known, _)| *known).collect();
    bail!(
        "`{value}` is not a {name}; choose one of: {}",
        names.join(", ")
    )
}

/// `on`, `off` or `default` (no value).
fn parse_flag(value: &str) -> Result<Option<bool>> {
    Ok(match value.trim().to_lowercase().as_str() {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" => Some(false),
        "default" | "auto" | "" => None,
        other => bail!("`{other}` is not on or off; use on, off or default"),
    })
}

fn clears(value: &str) -> bool {
    matches!(value.trim(), "off" | "none" | "default" | "auto" | "")
}

/// Changes one setting in memory and says what changed. The caller saves.
pub fn set(settings: &mut Settings, key: &str, value: &str) -> Result<String> {
    let message = set_value(settings, key, value);
    if settings
        .config
        .worktree
        .as_ref()
        .is_some_and(|w| *w == Default::default())
    {
        settings.config.worktree = None;
    }
    message
}

fn set_value(settings: &mut Settings, key: &str, value: &str) -> Result<String> {
    if let Some(slot) = ModelSlot::from_key(key) {
        let saved = commands::set_model(settings, slot, value)?;
        return Ok(commands::saved_message(slot, saved.as_deref()));
    }
    let config = &mut settings.config;
    match key {
        "rank" => {
            config.rank = if clears(value) {
                None
            } else {
                Some(choose("ranking", value, RANKS)?)
            };
            Ok(match &config.rank {
                Some(rank) => format!("router models rank by {rank}"),
                None => "router models use their own ranking".to_string(),
            })
        }
        "effort" => {
            config.effort = if clears(value) {
                None
            } else {
                Some(choose("effort", value, EFFORTS)?)
            };
            Ok(match &config.effort {
                Some(effort) => format!("reasoning effort is {effort}"),
                None => "reasoning effort is the model's own".to_string(),
            })
        }
        "ui" => {
            config.ui = if clears(value) {
                None
            } else {
                Some(choose("interface", value, UIS)?)
            };
            Ok(match &config.ui {
                Some(ui) => format!("`arc` opens the {ui} menu"),
                None => {
                    "`arc` opens the full-screen menu when the terminal is large enough".to_string()
                }
            })
        }
        "ttft" => {
            config.ttft_ms = if clears(value) {
                None
            } else {
                let ms: u32 = value
                    .trim()
                    .trim_end_matches("ms")
                    .parse()
                    .with_context(|| format!("`{value}` is not a number of milliseconds"))?;
                if ms == 0 {
                    bail!("the first-token limit must be more than 0 ms");
                }
                Some(ms)
            };
            Ok(match config.ttft_ms {
                Some(ms) => format!("a request waits at most {ms} ms for a first token"),
                None => {
                    "`arc` sends no first-token limit; the router model may set its own".to_string()
                }
            })
        }
        "rules" => {
            if !clears(value) && !value.trim_start().starts_with('{') {
                let (rules, message) = crate::rules::assign(config.rules.as_deref(), value)?;
                config.rules = rules;
                return Ok(message);
            }
            config.rules = if clears(value) {
                None
            } else {
                Some(rules_header(value)?)
            };
            Ok(match &config.rules {
                Some(rules) => format!("requests carry the rules {rules}"),
                None => "requests carry no saved rules".to_string(),
            })
        }
        "claude-share" => {
            config.claude_share = match value.trim() {
                "default" | "" => None,
                list => Some(Share::parse_list(list)?),
            };
            Ok(match &config.claude_share {
                Some(shares) => format!(
                    "arc claude shares {} with a plain claude",
                    Share::list(shares)
                ),
                None => "arc claude asks what to share at its next start".to_string(),
            })
        }
        "worktree.enabled" => {
            let flag = parse_flag(value)?;
            config.worktree.get_or_insert_with(Default::default).enabled = flag;
            Ok(if flag == Some(true) {
                "every run uses a new worktree".to_string()
            } else {
                "a run uses a worktree only with --worktree".to_string()
            })
        }
        "worktree.keep" => {
            let flag = parse_flag(value)?;
            config.worktree.get_or_insert_with(Default::default).keep = flag;
            Ok(if flag == Some(true) {
                "a worktree that a run left unchanged stays".to_string()
            } else {
                "a worktree that a run left unchanged goes".to_string()
            })
        }
        "worktree.base" => {
            let worktree = config.worktree.get_or_insert_with(Default::default);
            worktree.base = (!clears(value)).then(|| value.trim().to_string());
            Ok(match &worktree.base {
                Some(base) => format!("a new worktree starts from {base}"),
                None => "a new worktree starts from HEAD".to_string(),
            })
        }
        "worktree.copy" => {
            let paths: Vec<String> = if clears(value) {
                vec![]
            } else {
                value
                    .split(',')
                    .map(|path| path.trim().to_string())
                    .filter(|path| !path.is_empty())
                    .collect()
            };
            for path in &paths {
                crate::worktree::inside_repo(path)?;
            }
            let worktree = config.worktree.get_or_insert_with(Default::default);
            worktree.copy = paths;
            Ok(if worktree.copy.is_empty() {
                "a new worktree gets no copied files".to_string()
            } else {
                format!("a new worktree gets a copy of {}", worktree.copy.join(", "))
            })
        }
        "worktree.setup" => {
            let worktree = config.worktree.get_or_insert_with(Default::default);
            worktree.setup = (!clears(value)).then(|| value.trim().to_string());
            Ok(match &worktree.setup {
                Some(setup) => format!("a new worktree runs `{setup}` before the tool starts"),
                None => "a new worktree runs no setup command".to_string(),
            })
        }
        "session-key" => {
            config.session_key = match value.trim() {
                "on" | "true" | "yes" | "default" => None,
                "off" | "false" | "no" => Some(false),
                other => bail!("`{other}` is not `on` or `off`"),
            };
            Ok(match config.session_key {
                Some(false) => "coding agents get the saved key itself".to_string(),
                _ => "coding agents get a key for each run, which ends with the run".to_string(),
            })
        }
        "tool" => {
            config.tool = if clears(value) {
                None
            } else {
                Some(crate::launch::find_tool(value.trim())?.id.to_string())
            };
            Ok(match &config.tool {
                Some(tool) => format!("`arc` with no command starts {tool}"),
                None => "`arc` with no command opens the menu".to_string(),
            })
        }
        "context" => {
            config.context_tokens = if clears(value) {
                None
            } else {
                Some(parse_tokens(value)?)
            };
            Ok(match config.context_tokens {
                Some(tokens) => format!(
                    "tools are told the window is {} tokens",
                    crate::models::tokens(tokens)
                ),
                None => "tools are told the window that the exchange states".to_string(),
            })
        }
        _ => bail!(
            "unknown setting `{key}`; choose one of: {}",
            KEYS.join(", ")
        ),
    }
}

pub async fn run(
    settings: &mut Settings,
    key: Option<String>,
    value: Option<String>,
    sources: bool,
) -> Result<()> {
    match (key, value) {
        (None, _) if sources => {
            println!("{}", summary(settings, true));
            Ok(())
        }
        (None, _) if interactive() => menu(settings).await,
        (None, _) => {
            println!("{}", summary(settings, false));
            Ok(())
        }
        (Some(key), None) => show(settings, &key),
        (Some(key), Some(value)) => assign(settings, &key, &value).await,
    }
}

fn show(settings: &Settings, key: &str) -> Result<()> {
    let rows = rows(settings);
    let Some(row) = rows.iter().find(|row| row[0] == key) else {
        bail!(
            "unknown setting `{key}`; choose one of: {}",
            KEYS.join(", ")
        );
    };
    println!("{}", row[1]);
    Ok(())
}

async fn assign(settings: &mut Settings, key: &str, value: &str) -> Result<()> {
    if let Some(slot) = ModelSlot::from_key(key) {
        return commands::model_in(settings, slot, Some(value.to_string()));
    }
    match key {
        "cap" => commands::cap(settings, Some(value.to_string())),
        "filter" => commands::model_apply(settings, &[value.to_string()]).await,
        _ => {
            let message = set(settings, key, value)?;
            settings.save()?;
            println!("{} {message}", style("✓").green().bold());
            settings.print_saved();
            if key == "worktree.setup" {
                crate::trust::allow_current(settings)?;
            }
            Ok(())
        }
    }
}

/// The value of a setting as every screen shows it: the menus, the table of
/// `arc config` and the full-screen settings pane. A key that is not a
/// setting gives an empty text.
pub fn display(settings: &Settings, key: &str) -> String {
    let config = &settings.config;
    let worktree = config.worktree.clone().unwrap_or_default();
    let or = |value: Option<String>, default: &str| value.unwrap_or_else(|| default.to_string());
    match key {
        "model" => settings.model().to_string(),
        "subagent-model" => or(config.subagent_model.clone(), "default"),
        "auto-mode-model" => or(config.auto_mode_model.clone(), "the subagent model"),
        "rank" => or(config.rank.clone(), "default"),
        "effort" => or(config.effort.clone(), "default"),
        "cap" => or(
            config.cap_usd.map(|c| format!("{} per request", usd(c))),
            "none",
        ),
        "ttft" => or(config.ttft_ms.map(|ms| format!("{ms} ms")), "none"),
        "context" => or(
            config.context_tokens.map(crate::models::tokens),
            "from the exchange",
        ),
        "filter" => or(config.model_filter.clone(), "none"),
        "rules" => or(config.rules.clone(), "none"),
        "ui" => or(config.ui.clone(), "automatic"),
        "claude-share" => or(
            config.claude_share.as_deref().map(Share::list),
            "ask at the next start",
        ),
        "session-key" => if config.session_key == Some(false) {
            "off"
        } else {
            "on"
        }
        .to_string(),
        "tool" => or(config.tool.clone(), "the menu"),
        "worktree.enabled" => or(worktree.enabled.map(|on| on.to_string()), "off"),
        "worktree.base" => or(worktree.base.clone(), "HEAD"),
        "worktree.copy" => or(
            (!worktree.copy.is_empty()).then(|| worktree.copy.join(", ")),
            "none",
        ),
        "worktree.setup" => or(worktree.setup.clone(), "none"),
        "worktree.keep" => or(worktree.keep.map(|on| on.to_string()), "off"),
        _ => String::new(),
    }
}

fn rows(settings: &Settings) -> Vec<Vec<String>> {
    KEYS.iter()
        .map(|key| vec![key.to_string(), display(settings, key)])
        .collect()
}

/// Whether the project file sets the setting `key`.
pub(crate) fn sets_project(project: &crate::config::Project, key: &str) -> bool {
    match key {
        "model" => project.model.is_some(),
        "subagent-model" => project.subagent_model.is_some(),
        "auto-mode-model" => project.auto_mode_model.is_some(),
        "rank" => project.rank.is_some(),
        "effort" => project.effort.is_some(),
        "cap" => project.cap_usd.is_some(),
        "ttft" => project.ttft_ms.is_some(),
        "context" => project.context_tokens.is_some(),
        "filter" => project.model_filter.is_some(),
        "rules" => project.rules.is_some(),
        "tool" => project.tool.is_some(),
        key if key.starts_with("worktree.") => project.worktree.is_some(),
        _ => false,
    }
}

fn summary(settings: &Settings, sources: bool) -> String {
    let mut rows = rows(settings);
    let mut headers = vec!["setting", "value"];
    let project = settings.layer.as_ref().map(|layer| layer.current());
    if sources {
        headers.push("from");
        for row in &mut rows {
            let set = project
                .as_ref()
                .is_some_and(|project| sets_project(project, &row[0]));
            row.push(if set { "project" } else { "global" }.to_string());
        }
    }
    let table = table(&headers, &rows);
    match &settings.layer {
        Some(layer) => format!(
            "{table}\nproject settings: {}\nglobal settings: {}",
            layer.path.display(),
            settings.path.display()
        ),
        None => table,
    }
}

/// Applies where a tool reads the setting. Said in the menu so a person does
/// not set what the tool ignores.
fn reach(key: &str) -> String {
    match key {
        "effort" => {
            let tools: Vec<&str> = harness::all()
                .iter()
                .filter(|tool| tool.caps.effort)
                .map(|tool| tool.name)
                .collect();
            format!("applies to {}", tools.join(", "))
        }
        "context" | "claude-share" => "applies to Claude Code".to_string(),
        "subagent-model" => {
            "applies to Claude Code and OpenCode; Claude Code uses Auto by default".to_string()
        }
        "auto-mode-model" => {
            "applies to Claude Code auto mode; must pass your guardrails".to_string()
        }
        "filter" => "applies to Claude Code and Codex".to_string(),
        "ttft" | "rules" => "applies to every tool that sends headers".to_string(),
        "ui" => "how `arc` opens".to_string(),
        "session-key" => "a key for each run, in place of the saved key".to_string(),
        _ => "applies to every tool".to_string(),
    }
}

async fn menu(settings: &mut Settings) -> Result<()> {
    let theme = ColorfulTheme::default();
    loop {
        let rows = rows(settings);
        let items: Vec<String> = rows
            .iter()
            .map(|row| {
                format!(
                    "{:<16} {:<28} {}",
                    row[0],
                    style(&row[1]).bold(),
                    style(reach(&row[0])).dim()
                )
            })
            .collect();
        let Some(index) = Select::with_theme(&theme)
            .with_prompt("Settings for coding agents (esc to finish)")
            .items(&items)
            .default(0)
            .interact_opt()?
        else {
            return Ok(());
        };
        let key = KEYS[index];
        let outcome = edit(settings, &theme, key).await;
        if let Err(e) = outcome {
            eprintln!("{} {e:#}", style("error:").red().bold());
        }
    }
}

async fn edit(settings: &mut Settings, theme: &ColorfulTheme, key: &str) -> Result<()> {
    if let Some(slot) = ModelSlot::from_key(key) {
        return picker::run(
            settings,
            picker::Query {
                slot,
                ..picker::Query::default()
            },
        )
        .await;
    }
    match key {
        "filter" => commands::model_apply(settings, &[]).await,
        "rank" => pick(settings, theme, key, "Ranking", RANKS),
        "ui" => pick(settings, theme, key, "Menu", UIS),
        "session-key" => pick(settings, theme, key, "Key for each run", SESSION_KEYS),
        "effort" => pick(settings, theme, key, "Reasoning effort", EFFORTS),
        "cap" => {
            let Some(value) = preset(theme, "Most one request may cost", CAPS, "No cap")? else {
                return Ok(());
            };
            commands::cap(settings, Some(value))
        }
        "ttft" => {
            let Some(value) = preset(theme, "Slowest first token", TTFTS, "No limit")? else {
                return Ok(());
            };
            apply(settings, key, &value)
        }
        "context" => {
            let Some(value) = preset(theme, "Window to tell tools", WINDOWS, "From the exchange")?
            else {
                return Ok(());
            };
            apply(settings, key, &value)
        }
        "claude-share" => pick_shares(settings, theme),
        "rules" => crate::rules::menu(settings, theme),
        _ => bail!("unknown setting `{key}`"),
    }
}

const CAPS: &[(&str, &str)] = &[
    ("0.10", "$0.10 per request"),
    ("0.25", "$0.25 per request"),
    ("0.50", "$0.50 per request"),
    ("1", "$1.00 per request"),
    ("2", "$2.00 per request"),
    ("5", "$5.00 per request"),
];

const TTFTS: &[(&str, &str)] = &[
    ("500", "500 ms"),
    ("1000", "1 second"),
    ("2000", "2 seconds"),
    ("5000", "5 seconds"),
];

const WINDOWS: &[(&str, &str)] = &[
    ("128k", "128k tokens"),
    ("200k", "200k tokens"),
    ("500k", "500k tokens"),
    ("1m", "1M tokens"),
];

/// A list of values to pick from, and a last row that removes the setting.
/// Returns the value to save, `off` for the removal, or `None` on Esc.
fn preset(
    theme: &ColorfulTheme,
    title: &str,
    options: &[(&str, &str)],
    off_label: &str,
) -> Result<Option<String>> {
    let mut items: Vec<&str> = options.iter().map(|(_, label)| *label).collect();
    items.push(off_label);
    let Some(index) = Select::with_theme(theme)
        .with_prompt(format!("{title} (esc to keep)"))
        .items(&items)
        .default(0)
        .interact_opt()?
    else {
        return Ok(None);
    };
    Ok(Some(
        options
            .get(index)
            .map_or("off", |(value, _)| *value)
            .to_string(),
    ))
}

fn apply(settings: &mut Settings, key: &str, value: &str) -> Result<()> {
    let message = set(settings, key, value)?;
    settings.save()?;
    println!("{} {message}", style("✓").green().bold());
    settings.print_saved();
    Ok(())
}

fn pick(
    settings: &mut Settings,
    theme: &ColorfulTheme,
    key: &str,
    title: &str,
    options: &[(&str, &str)],
) -> Result<()> {
    let mut items = vec!["Default".to_string()];
    items.extend(
        options
            .iter()
            .map(|(name, what)| format!("{name:<10} {}", style(what).dim())),
    );
    let Some(index) = Select::with_theme(theme)
        .with_prompt(title)
        .items(&items)
        .default(0)
        .interact_opt()?
    else {
        return Ok(());
    };
    let value = if index == 0 {
        "default"
    } else {
        options[index - 1].0
    };
    let message = set(settings, key, value)?;
    settings.save()?;
    println!("{} {message}", style("✓").green().bold());
    settings.print_saved();
    Ok(())
}

fn pick_shares(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let saved = settings.config.claude_share.clone().unwrap_or_default();
    let items: Vec<String> = Share::ALL
        .iter()
        .map(|share| format!("{:<13} {}", share.name(), style(share.describe()).dim()))
        .collect();
    let defaults: Vec<bool> = Share::ALL.iter().map(|s| saved.contains(s)).collect();
    let Some(picked) = MultiSelect::with_theme(theme)
        .with_prompt("Share with a plain claude (space selects, enter confirms, esc keeps)")
        .items(&items)
        .defaults(&defaults)
        .interact_opt()?
    else {
        return Ok(());
    };
    let shares: Vec<Share> = picked.iter().map(|&i| Share::ALL[i]).collect();
    apply(settings, "claude-share", &Share::list(&shares))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn settings() -> Settings {
        Settings::resolve(Config::default(), "c".into(), |_| None)
    }

    #[test]
    fn a_window_reads_in_thousands_and_millions() {
        assert_eq!(parse_tokens("200k").unwrap(), 200_000);
        assert_eq!(parse_tokens("1M").unwrap(), 1_000_000);
        assert_eq!(parse_tokens("1.5m").unwrap(), 1_500_000);
        assert_eq!(parse_tokens("128000").unwrap(), 128_000);
        assert!(parse_tokens("12").is_err());
        assert!(parse_tokens("lots").is_err());
    }

    #[test]
    fn the_subagent_and_auto_mode_models_are_set_shown_and_cleared() {
        let mut s = settings();
        assert_eq!(display(&s, "subagent-model"), "default");
        assert_eq!(display(&s, "auto-mode-model"), "the subagent model");
        assert_eq!(
            set(&mut s, "subagent-model", "kimi").unwrap(),
            "subagent model is now kimi-k3.1-pro"
        );
        set(&mut s, "auto-mode-model", "haiku").unwrap();
        assert_eq!(display(&s, "subagent-model"), "kimi-k3.1-pro");
        assert_eq!(display(&s, "auto-mode-model"), "claude-haiku-5-5");
        assert!(set(&mut s, "auto-mode-model", "ls").is_err());
        set(&mut s, "auto-mode-model", "off").unwrap();
        assert_eq!(s.config.auto_mode_model, None);
        assert_eq!(s.config.subagent_model.as_deref(), Some("kimi-k3.1-pro"));
        let project = crate::config::Project {
            subagent_model: Some("glm-5.3".to_string()),
            ..Default::default()
        };
        assert!(sets_project(&project, "subagent-model"));
        assert!(!sets_project(&project, "auto-mode-model"));
    }

    #[test]
    fn a_ranking_is_checked_and_can_be_cleared() {
        let mut s = settings();
        set(&mut s, "rank", "Economy").unwrap();
        assert_eq!(s.config.rank.as_deref(), Some("economy"));
        assert!(set(&mut s, "rank", "bestest").is_err());
        assert_eq!(
            s.config.rank.as_deref(),
            Some("economy"),
            "a refusal changes nothing"
        );
        set(&mut s, "rank", "default").unwrap();
        assert_eq!(s.config.rank, None);
    }

    #[test]
    fn rules_are_saved_as_compact_json_and_a_header_cannot_set_the_models() {
        let mut s = settings();
        set(
            &mut s,
            "rules",
            r#"{ "region_policy": ["eu"], "fast": true }"#,
        )
        .unwrap();
        assert_eq!(
            s.config.rules.as_deref(),
            Some(r#"{"fast":true,"region_policy":["eu"]}"#)
        );
        for bad in [
            "not json",
            "[]",
            "{}",
            r#"{"models":["a"]}"#,
            r#"{"strategy":{}}"#,
        ] {
            assert!(set(&mut s, "rules", bad).is_err(), "{bad}");
        }
        assert!(s.config.rules.is_some(), "a refusal changes nothing");
        set(&mut s, "rules", "off").unwrap();
        assert_eq!(s.config.rules, None);
    }

    #[test]
    fn effort_ttft_and_context_are_set_and_cleared() {
        let mut s = settings();
        set(&mut s, "effort", "high").unwrap();
        set(&mut s, "ttft", "1500ms").unwrap();
        set(&mut s, "context", "1m").unwrap();
        assert_eq!(s.config.effort.as_deref(), Some("high"));
        assert_eq!(s.config.ttft_ms, Some(1500));
        assert_eq!(s.config.context_tokens, Some(1_000_000));
        for key in ["effort", "ttft", "context"] {
            set(&mut s, key, "off").unwrap();
        }
        assert_eq!(s.config.effort, None);
        assert_eq!(s.config.ttft_ms, None);
        assert_eq!(s.config.context_tokens, None);
        assert!(set(&mut s, "ttft", "0").is_err());
        assert!(set(&mut s, "effort", "extreme").is_err());
        assert!(set(&mut s, "colour", "red").is_err());
    }

    #[test]
    fn the_claude_share_is_a_list_and_none_is_not_a_removal() {
        let mut s = settings();
        set(&mut s, "claude-share", "plugins, instructions").unwrap();
        assert_eq!(
            s.config.claude_share,
            Some(vec![Share::Instructions, Share::Plugins])
        );
        assert!(set(&mut s, "claude-share", "instructions,history").is_err());
        set(&mut s, "claude-share", "none").unwrap();
        assert_eq!(
            s.config.claude_share,
            Some(vec![]),
            "none shares nothing, and the question does not come again"
        );
        set(&mut s, "claude-share", "default").unwrap();
        assert_eq!(s.config.claude_share, None, "the next start asks again");
    }

    #[test]
    fn every_setting_shows_a_value() {
        let s = settings();
        for key in KEYS {
            assert!(!display(&s, key).is_empty(), "{key}");
        }
        assert_eq!(display(&s, "nothing"), "");
    }

    #[test]
    fn every_setting_has_a_row() {
        let rows = rows(&settings());
        let names: Vec<&str> = rows.iter().map(|row| row[0].as_str()).collect();
        assert_eq!(names, KEYS);
    }

    #[test]
    fn the_worktree_settings_are_set_checked_and_cleared() {
        let mut s = settings();
        set(&mut s, "worktree.enabled", "on").unwrap();
        set(&mut s, "worktree.copy", ".env, config/local.toml").unwrap();
        set(&mut s, "worktree.setup", "npm ci").unwrap();
        set(&mut s, "worktree.base", "main").unwrap();
        set(&mut s, "worktree.keep", "off").unwrap();
        let w = s.config.worktree.clone().unwrap();
        assert_eq!(w.enabled, Some(true));
        assert_eq!(w.copy, [".env", "config/local.toml"]);
        assert_eq!(w.setup.as_deref(), Some("npm ci"));
        assert_eq!(w.keep, Some(false));
        assert!(set(&mut s, "worktree.copy", "../secrets").is_err());
        assert!(set(&mut s, "worktree.enabled", "maybe").is_err());
        for key in ["enabled", "copy", "setup", "base", "keep"] {
            set(&mut s, &format!("worktree.{key}"), "default").unwrap();
        }
        assert_eq!(s.config.worktree, None, "an empty table is not kept");
    }
}
