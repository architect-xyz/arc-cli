//! The purchasing rules that `arc config rules` saves and sends in the `x-architect-rules` header.
//!
//! The list is the `exchange` limits of the router that a header may set. The
//! router checks each value again, so a rule that this list lacks still works
//! as JSON: `arc config rules '{"name":value}'`.

use crate::config::Settings;
use anyhow::{Context, Result, bail};
use console::style;
use dialoguer::{Input, Select, theme::ColorfulTheme};
use serde_json::{Map, Value, json};

type Rules = Map<String, Value>;

pub enum Kind {
    Choice(&'static [&'static str]),
    Bool,
    Int {
        min: u64,
        max: u64,
    },
    Number {
        min: f64,
        max: f64,
    },
    /// A price in USD per million tokens, or per unit. More than 0.
    Price,
    /// Names, separated by commas.
    List,
    Text,
    /// Provider claims, separated by commas. Saved as `{"require": [...]}`.
    Claims,
}

pub struct Rule {
    pub name: &'static str,
    pub kind: Kind,
    pub about: &'static str,
    /// The group of the `exchange` block that holds the rule, for a rule that
    /// has no flat name.
    pub group: Option<&'static str>,
}

const fn rule(name: &'static str, kind: Kind, about: &'static str) -> Rule {
    Rule {
        name,
        kind,
        about,
        group: None,
    }
}

/// A rule that only the `rank` group holds.
const fn ranked(name: &'static str, kind: Kind, about: &'static str) -> Rule {
    Rule {
        name,
        kind,
        about,
        group: Some("rank"),
    }
}

pub const RETENTION: &str = "retention_policy";

pub const RULES: &[Rule] = &[
    rule(
        RETENTION,
        Kind::Choice(&["none", "allowed"]),
        "none: only providers that keep no prompt (zero data retention)",
    ),
    rule(
        "region_policy",
        Kind::List,
        "regions where the deployment can be, such as eu,us",
    ),
    rule(
        "provider_requirements",
        Kind::Claims,
        "claims a provider must hold, such as zero_retention,soc2_type2",
    ),
    rule(
        "allowed_providers",
        Kind::List,
        "provider handles or patterns that can compete",
    ),
    rule(
        "excluded_providers",
        Kind::List,
        "provider handles that must not compete",
    ),
    rule(
        "preferred_providers",
        Kind::List,
        "providers to try first, in this order",
    ),
    rule(
        "allowed_creators",
        Kind::List,
        "creators whose models can compete, such as openai,meta",
    ),
    rule(
        "excluded_models",
        Kind::List,
        "names or patterns that must not serve the job, such as gpt-*",
    ),
    rule(
        "cost_tier",
        Kind::Choice(&["any", "low", "medium", "high", "xhigh", "max"]),
        "the cost tier to buy; any removes the limit",
    ),
    rule(
        "max_input_usd_per_mtok",
        Kind::Price,
        "the most an input rate may be, USD per million tokens",
    ),
    rule(
        "max_output_usd_per_mtok",
        Kind::Price,
        "the most an output rate may be, USD per million tokens",
    ),
    rule(
        "max_cache_read_usd_per_mtok",
        Kind::Price,
        "the most a cache read rate may be, USD per million tokens",
    ),
    rule(
        "max_cache_write_usd_per_mtok",
        Kind::Price,
        "the most a cache write rate may be, USD per million tokens",
    ),
    rule(
        "max_usd_per_unit",
        Kind::Price,
        "the most one image, character or second of video may cost",
    ),
    rule(
        "completion_ms",
        Kind::Int {
            min: 1,
            max: u32::MAX as u64,
        },
        "the slowest time to completion, in milliseconds",
    ),
    rule(
        "min_throughput_tps",
        Kind::Int {
            min: 1,
            max: u32::MAX as u64,
        },
        "the lowest output speed, in tokens per second",
    ),
    rule("fast", Kind::Bool, "a stricter service threshold"),
    rule(
        "allow_single_supplier",
        Kind::Bool,
        "accept an award when one independent supplier is eligible",
    ),
    rule(
        "cache",
        Kind::Choice(&["auto", "buyer", "off"]),
        "who places prompt-cache breakpoints",
    ),
    rule(
        "expected_cache_hit_rate",
        Kind::Number { min: 0.0, max: 1.0 },
        "the share of input you expect to read from a cache, 0 to 1",
    ),
    ranked(
        "strict_output_limit",
        Kind::Bool,
        "refuse a max_tokens that no offer accepts, instead of lowering it",
    ),
    ranked(
        "reasoning_fallback",
        Kind::Choice(&["exact", "nearest", "any"]),
        "the reasoning level to allow when an offer does not take the asked one",
    ),
    rule(
        "failure_risk_ranking",
        Kind::Bool,
        "rank by charge divided by the chance of a good answer",
    ),
    rule(
        "response_cache",
        Kind::Bool,
        "turn the response cache on or off",
    ),
    rule(
        "response_cache_ttl_seconds",
        Kind::Int {
            min: 1,
            max: 86_400,
        },
        "seconds to keep a new response-cache entry",
    ),
    rule(
        "sticky",
        Kind::Bool,
        "keep a session on the deployment that served its last turn",
    ),
    rule(
        "session_pin",
        Kind::Choice(&["on", "off"]),
        "whether Auto pins a session to the deployment that holds its cache",
    ),
    rule(
        "session_pin_margin",
        Kind::Number {
            min: 0.0,
            max: 50.0,
        },
        "the score points a rival must add before Auto moves a pinned session",
    ),
    rule(
        "workload_profile",
        Kind::Text,
        "a named workload profile, for offers that target one",
    ),
    rule(
        "latency_nanos_per_ms",
        Kind::Int {
            min: 0,
            max: 1_000_000_000,
        },
        "the value of one millisecond of wait, in nano-USD; 0 ranks by price alone",
    ),
];

pub fn find(name: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.name == name)
}

fn names() -> String {
    RULES
        .iter()
        .map(|rule| rule.name)
        .collect::<Vec<_>>()
        .join(", ")
}

impl Rule {
    /// What a value may be, for a prompt or an error.
    pub fn hint(&self) -> String {
        match &self.kind {
            Kind::Choice(choices) => choices.join(" | "),
            Kind::Bool => "true | false".to_string(),
            Kind::Int { min, max } => format!("a whole number from {min} to {max}"),
            Kind::Number { min, max } => format!("a number from {min} to {max}"),
            Kind::Price => "a number more than 0".to_string(),
            Kind::List | Kind::Claims => "names separated by commas".to_string(),
            Kind::Text => "text".to_string(),
        }
    }

    pub fn parse(&self, text: &str) -> Result<Value> {
        let text = text.trim();
        let bad = || {
            format!(
                "`{text}` is not valid for {}: use {}",
                self.name,
                self.hint()
            )
        };
        let value = match &self.kind {
            Kind::Choice(choices) => {
                if !choices.contains(&text) {
                    bail!(bad());
                }
                json!(text)
            }
            Kind::Bool => match text.to_ascii_lowercase().as_str() {
                "true" | "on" | "yes" => json!(true),
                "false" | "no" => json!(false),
                _ => bail!(bad()),
            },
            Kind::Int { min, max } => {
                let number: u64 = text.parse().with_context(bad)?;
                if !(*min..=*max).contains(&number) {
                    bail!(bad());
                }
                json!(number)
            }
            Kind::Number { min, max } => {
                let number: f64 = text.parse().with_context(bad)?;
                if !number.is_finite() || number < *min || number > *max {
                    bail!(bad());
                }
                json!(number)
            }
            Kind::Price => {
                let number: f64 = text.trim_start_matches('$').parse().with_context(bad)?;
                if !number.is_finite() || number <= 0.0 {
                    bail!(bad());
                }
                json!(number)
            }
            Kind::List => json!(list(text).with_context(bad)?),
            Kind::Claims => json!({ "require": list(text).with_context(bad)? }),
            Kind::Text => {
                if text.is_empty() {
                    bail!(bad());
                }
                json!(text)
            }
        };
        if !value.to_string().is_ascii() {
            bail!("a header holds ASCII only; write other characters as \\uXXXX");
        }
        Ok(value)
    }
}

fn list(text: &str) -> Result<Vec<String>> {
    let items: Vec<String> = text
        .split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    if items.is_empty() {
        bail!("the list is empty");
    }
    Ok(items)
}

/// A saved value as one short piece of text.
pub fn show(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(show).collect::<Vec<_>>().join(","),
        Value::Object(map) => match map.get("require") {
            Some(claims) => show(claims),
            None => value.to_string(),
        },
        other => other.to_string(),
    }
}

/// The saved rules as a map. Rules that are not a JSON object are an error,
/// because a change would drop them.
pub fn read(saved: Option<&str>) -> Result<Rules> {
    let Some(text) = saved else {
        return Ok(Map::new());
    };
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => Ok(map),
        _ => bail!("the saved rules are not a JSON object; fix them with `arc config rules`"),
    }
}

/// Returns the saved rules with one rule changed, or removed when `value` is
/// `None`. Every other rule stays. Empty rules become `None`.
pub fn set(saved: Option<&str>, name: &str, value: Option<Value>) -> Result<Option<String>> {
    let mut rules = read(saved)?;
    let group = find(name).and_then(|rule| rule.group);
    let holder = match group {
        Some(group) => match rules.entry(group).or_insert_with(|| json!({})) {
            Value::Object(map) => map,
            _ => bail!(
                "the saved `{group}` rules are not a JSON object; fix them with `arc config rules`"
            ),
        },
        None => &mut rules,
    };
    match value {
        Some(value) => {
            holder.insert(name.to_string(), value);
        }
        None => {
            holder.remove(name);
        }
    }
    if let Some(group) = group
        && rules
            .get(group)
            .and_then(Value::as_object)
            .is_some_and(Map::is_empty)
    {
        rules.remove(group);
    }
    Ok((!rules.is_empty()).then(|| Value::Object(rules).to_string()))
}

/// The saved value of `rule`, in its group when it has one.
fn saved_value<'a>(saved: &'a Rules, rule: &Rule) -> Option<&'a Value> {
    match rule.group {
        Some(group) => saved.get(group)?.get(rule.name),
        None => saved.get(rule.name),
    }
}

/// The saved choice of the rule `name`, or `None` when the rules hold no
/// choice that the rule knows.
pub fn saved_choice(saved: Option<&str>, name: &str) -> Option<&'static str> {
    let rules = read(saved).ok()?;
    let rule = find(name)?;
    let Kind::Choice(choices) = &rule.kind else {
        return None;
    };
    let value = saved_value(&rules, rule)?.as_str()?;
    choices.iter().copied().find(|choice| *choice == value)
}

/// Applies `name=value` to the saved rules. `name=off` removes the rule.
pub fn assign(saved: Option<&str>, text: &str) -> Result<(Option<String>, String)> {
    let Some((name, value)) = text.split_once('=') else {
        bail!(
            "write a rule as name=value, such as region_policy=eu, or as JSON. Rules: {}",
            names()
        );
    };
    let name = name.trim();
    let Some(rule) = find(name) else {
        bail!("unknown rule `{name}`; choose one of: {}", names());
    };
    let value = value.trim();
    if matches!(value, "off" | "none" | "default" | "")
        && !matches!(rule.kind, Kind::Choice(c) if c.contains(&value))
    {
        return Ok((set(saved, name, None)?, format!("{name} removed")));
    }
    let parsed = rule.parse(value)?;
    let message = format!("{name} is {}", show(&parsed));
    Ok((set(saved, name, Some(parsed))?, message))
}

/// The menu of `arc config`: every rule with its saved value. A pick opens
/// a prompt for that rule.
pub fn menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    loop {
        let saved = read(settings.config.rules.as_deref())?;
        let mut items: Vec<String> = RULES
            .iter()
            .map(|rule| {
                let current = saved_value(&saved, rule).map(show);
                format!(
                    "{:<30} {:<18} {}",
                    rule.name,
                    style(current.as_deref().unwrap_or("-")).bold(),
                    style(rule.about).dim()
                )
            })
            .collect();
        items.push("Edit all rules as JSON".to_string());
        let Some(index) = Select::with_theme(theme)
            .with_prompt("Purchasing rules (esc to finish)")
            .items(&items)
            .default(0)
            .interact_opt()?
        else {
            return Ok(());
        };
        let outcome = match RULES.get(index) {
            Some(rule) => edit(settings, theme, rule, saved_value(&saved, rule)),
            None => edit_json(settings, theme),
        };
        if let Err(e) = outcome {
            eprintln!("{} {e:#}", style("error:").red().bold());
        }
    }
}

fn edit(
    settings: &mut Settings,
    theme: &ColorfulTheme,
    rule: &Rule,
    current: Option<&Value>,
) -> Result<()> {
    let value = match &rule.kind {
        Kind::Choice(_) | Kind::Bool => {
            let choices: Vec<&str> = match &rule.kind {
                Kind::Choice(choices) => choices.to_vec(),
                _ => vec!["true", "false"],
            };
            let mut items: Vec<String> = choices.iter().map(|c| c.to_string()).collect();
            items.push("Remove the rule".to_string());
            let Some(index) = Select::with_theme(theme)
                .with_prompt(format!("{}: {} (esc to keep)", rule.name, rule.about))
                .items(&items)
                .default(0)
                .interact_opt()?
            else {
                return Ok(());
            };
            match choices.get(index) {
                Some(choice) => Some(rule.parse(choice)?),
                None => None,
            }
        }
        _ => {
            let text: String = Input::with_theme(theme)
                .with_prompt(format!(
                    "{}: {} (empty keeps it, `off` removes it)",
                    rule.name,
                    rule.hint()
                ))
                .with_initial_text(current.map(show).unwrap_or_default())
                .allow_empty(true)
                .interact_text()?;
            match text.trim() {
                "" => return Ok(()),
                "off" => None,
                text => Some(rule.parse(text)?),
            }
        }
    };
    let message = match &value {
        Some(value) => format!("{} is {}", rule.name, show(value)),
        None => format!("{} removed", rule.name),
    };
    settings.config.rules = set(settings.config.rules.as_deref(), rule.name, value)?;
    settings.save()?;
    println!("{} {message}", style("✓").green().bold());
    Ok(())
}

fn edit_json(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let text: String = Input::with_theme(theme)
        .with_prompt("Rules as JSON, such as {\"region_policy\":[\"eu\"]} (`off` removes them)")
        .with_initial_text(settings.config.rules.clone().unwrap_or_default())
        .allow_empty(true)
        .interact_text()?;
    if text.trim().is_empty() {
        return Ok(());
    }
    let message = crate::options::set(settings, "rules", &text)?;
    settings.save()?;
    println!("{} {message}", style("✓").green().bold());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_reads_its_values_and_refuses_the_rest() {
        let get = |name: &str, text: &str| find(name).unwrap().parse(text);
        assert_eq!(get(RETENTION, "allowed").unwrap(), json!("allowed"));
        assert!(get(RETENTION, "maybe").is_err());
        assert_eq!(get("fast", "on").unwrap(), json!(true));
        assert!(get("fast", "2").is_err());
        assert_eq!(get("completion_ms", "5000").unwrap(), json!(5000));
        assert!(get("completion_ms", "0").is_err());
        assert!(get("response_cache_ttl_seconds", "86401").is_err());
        assert_eq!(get("expected_cache_hit_rate", "0.9").unwrap(), json!(0.9));
        assert!(get("expected_cache_hit_rate", "1.5").is_err());
        assert_eq!(get("max_output_usd_per_mtok", "$2").unwrap(), json!(2.0));
        assert!(get("max_output_usd_per_mtok", "0").is_err());
        assert_eq!(
            get("region_policy", "eu, us,").unwrap(),
            json!(["eu", "us"])
        );
        assert!(get("region_policy", " , ").is_err());
        assert_eq!(
            get("provider_requirements", "zero_retention").unwrap(),
            json!({"require": ["zero_retention"]})
        );
        assert!(get("workload_profile", "caf\u{e9}").is_err());
    }

    #[test]
    fn name_equals_value_sets_and_off_removes() {
        let (saved, message) = assign(None, "cost_tier=low").unwrap();
        assert_eq!(saved.as_deref(), Some(r#"{"cost_tier":"low"}"#));
        assert_eq!(message, "cost_tier is low");
        let (saved, _) = assign(saved.as_deref(), "region_policy=eu").unwrap();
        let (saved, message) = assign(saved.as_deref(), "cost_tier=off").unwrap();
        assert_eq!(saved.as_deref(), Some(r#"{"region_policy":["eu"]}"#));
        assert_eq!(message, "cost_tier removed");
        assert!(assign(None, "nope=1").is_err());
        assert!(assign(None, "region_policy").is_err());
    }

    #[test]
    fn a_choice_named_none_is_a_value_and_not_a_removal() {
        let (saved, _) = assign(None, "retention_policy=none").unwrap();
        assert_eq!(saved.as_deref(), Some(r#"{"retention_policy":"none"}"#));
    }

    #[test]
    fn a_rank_rule_is_saved_in_the_rank_group() {
        let (saved, message) = assign(None, "reasoning_fallback=nearest").unwrap();
        assert_eq!(
            saved.as_deref(),
            Some(r#"{"rank":{"reasoning_fallback":"nearest"}}"#)
        );
        assert_eq!(message, "reasoning_fallback is nearest");
        let rules = read(saved.as_deref()).unwrap();
        assert_eq!(
            saved_value(&rules, find("reasoning_fallback").unwrap()),
            Some(&json!("nearest"))
        );
        let error = assign(None, "reasoning_fallback=turbo").unwrap_err();
        assert!(error.to_string().contains("use exact | "), "{error}");
        let (saved, _) = assign(saved.as_deref(), "reasoning_fallback=off").unwrap();
        assert_eq!(saved, None);
    }
}
