//! `arc model`, `arc cap` and `arc zdr`: the three saved models, the model filter, the request cap
//! and the data-retention rule.

use crate::config::{ModelSlot, Settings};
use crate::harness::agents::claude;
use crate::models::{filter, name};
use crate::rules;
use crate::ui::{interactive, usd};
use anyhow::{Context, Result, bail};
use console::style;

/// `arc model [name] [--subagent <name>] [--auto-mode <name>]`: saves each
/// model that is given.
pub fn models(
    settings: &mut Settings,
    primary: Option<String>,
    subagent: Option<String>,
    auto_mode: Option<String>,
) -> Result<()> {
    for (slot, name) in [
        (ModelSlot::Primary, primary),
        (ModelSlot::Subagent, subagent),
        (ModelSlot::AutoMode, auto_mode),
    ] {
        if name.is_some() {
            model_in(settings, slot, name)?;
        }
    }
    Ok(())
}

/// Shows the model of `slot`, or saves `name` there. `off` removes it. The
/// exchange judges the name when a tool uses it, so a name it does not know
/// fails there.
pub fn model_in(settings: &mut Settings, slot: ModelSlot, name: Option<String>) -> Result<()> {
    let Some(name) = name else {
        println!("{}", crate::options::display(settings, slot.key()));
        return Ok(());
    };
    let saved = set_model(settings, slot, &name)?;
    settings.save()?;
    println!(
        "{} {}",
        style("✓").green().bold(),
        saved_message(slot, saved.as_deref())
    );
    settings.print_saved();
    if saved.as_deref().is_some_and(name::is_auto) {
        println!(
            "{}",
            style("Auto needs a price bound; tools get a cap of $1.00 per request unless you set `arc cap`.").dim()
        );
    }
    Ok(())
}

/// What a change of the model of `slot` to `saved` means.
pub fn saved_message(slot: ModelSlot, saved: Option<&str>) -> String {
    match (slot, saved) {
        (_, Some(name)) => format!("{} is now {name}", slot.noun()),
        (ModelSlot::Primary, None) => {
            "primary model removed; coding agents use their own default".to_string()
        }
        (ModelSlot::Subagent, None) => "subagent model removed; Claude Code subagents use Auto, and OpenCode subagents use the primary model".to_string(),
        (ModelSlot::AutoMode, None) => "auto mode model removed; Claude Code chooses it, which under `arc claude` is the subagent model".to_string(),
    }
}

/// Changes the model of `slot` in memory and returns the new name, or `None`
/// when the value removes it. The caller saves. An alias is saved as its
/// model id. `list` is refused because it is the `--list` flag typed as a
/// word, not a model.
pub fn set_model(settings: &mut Settings, slot: ModelSlot, value: &str) -> Result<Option<String>> {
    let name = name::normalize(value);
    let name = claude::alias_with(&name, &settings.config.model_aliases).unwrap_or(name);
    let field = slot.field(&mut settings.config);
    match name.as_str() {
        "" => bail!("a model name cannot be empty"),
        "off" | "none" | "default" => {
            *field = None;
            return Ok(None);
        }
        "list" | "ls" => bail!(
            "`{name}` is not a model: run `arc model --list` to print the models, or `arc model off` to remove the default"
        ),
        _ => {}
    }
    *field = Some(name.clone());
    Ok(Some(name))
}

/// Lists the aliases, shows one, saves one or removes one. A saved alias holds
/// the model id, so a later change of a built-in alias does not move it.
pub fn model_alias(
    settings: &mut Settings,
    name: Option<String>,
    model: Option<String>,
) -> Result<()> {
    let name = name.filter(|name| !(model.is_none() && name == "list"));
    let Some(name) = name else {
        for (alias, id) in claude::ALIASES {
            println!("{alias:<12} {id}");
        }
        for (alias, id) in &settings.config.model_aliases {
            println!("{alias:<12} {id}  (yours)");
        }
        return Ok(());
    };
    let Some(model) = model else {
        match settings.config.model_aliases.get(&name) {
            Some(id) => println!("{id}"),
            None => match claude::alias(&name) {
                Some(id) => println!("{id}"),
                None => bail!("no alias `{name}`: run `arc model alias` to list them"),
            },
        }
        return Ok(());
    };
    if matches!(model.as_str(), "off" | "none") {
        if settings.config.model_aliases.remove(&name).is_none() {
            bail!("no saved alias `{name}`: built-in aliases cannot be removed");
        }
        settings.save()?;
        println!(
            "{} alias {} removed",
            style("✓").green().bold(),
            style(&name).bold()
        );
        return Ok(());
    }
    let id = claude::model_with(&model, &settings.config.model_aliases)?;
    save_alias(settings, &name, &id)?;
    println!(
        "{} alias {} is now {}",
        style("✓").green().bold(),
        style(&name).bold(),
        style(&id).bold()
    );
    Ok(())
}

/// Saves `name` as an alias of the model `id` and writes the settings file.
pub fn save_alias(settings: &mut Settings, name: &str, id: &str) -> Result<()> {
    claude::check_alias_name(name)?;
    settings
        .config
        .model_aliases
        .insert(name.to_string(), id.to_string());
    settings.save()
}

/// Sets the filters on the model list that coding agents read, from a link to
/// the models page or from `key=value` pairs. With nothing to apply, a person
/// at a terminal chooses the filters in a wizard, and a script gets the saved
/// filter back.
pub async fn model_apply(settings: &mut Settings, parts: &[String]) -> Result<()> {
    if parts.is_empty() {
        if interactive() {
            return crate::models::wizard::run(settings).await;
        }
        match &settings.config.model_filter {
            Some(filter) => println!("{filter}"),
            None => println!("no filter (coding agents see every model)"),
        }
        return Ok(());
    }
    let off = matches!(parts, [only] if matches!(only.as_str(), "off" | "none"));
    let (filter, ignored) = if off {
        (None, vec![])
    } else {
        filter::normalize_with_notes(parts)?
    };
    if filter.is_none() && !off {
        bail!(
            "no filter in that. Write `key=value`, paste a link from the models page, or use `off` to remove the filter"
        );
    }
    settings.config.model_filter = filter.clone();
    settings.save()?;
    match &filter {
        Some(filter) => println!(
            "{} coding agents see only the models that pass {}",
            style("✓").green().bold(),
            style(filter).bold()
        ),
        None => println!("{} filter removed", style("✓").green().bold()),
    }
    settings.print_saved();
    if !ignored.is_empty() {
        println!(
            "{}",
            style(format!(
                "Left out, because they are page settings and not filters: {}",
                ignored.join(", ")
            ))
            .dim()
        );
    }
    if settings.api_key.is_some()
        && let Ok(cards) = crate::models::fetch(
            settings,
            filter.as_deref(),
            std::time::Duration::from_secs(8),
        )
        .await
    {
        println!("{}", style(format!("{} models pass.", cards.len())).dim());
    }
    Ok(())
}

/// Opens the models page, with the saved filter in the address so the page
/// shows the list that coding agents see.
pub fn model_open(settings: &Settings, search: Option<String>, open: bool) -> Result<()> {
    let app = settings.app_url.as_deref().context(
        "cannot tell where the web application is: set INFERENCE_APP_URL, or `app_url` in the config file",
    )?;
    let url = models_page_url(
        app,
        settings.config.model_filter.as_deref(),
        search.as_deref(),
    );
    println!("{url}");
    if open {
        crate::browser::open(&url);
    }
    Ok(())
}

fn models_page_url(app: &str, filter: Option<&str>, search: Option<&str>) -> String {
    let mut query: Vec<String> = filter.map(str::to_string).into_iter().collect();
    if let Some(search) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let encoded: String = search
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect();
        query.push(format!("q={encoded}"));
    }
    if query.is_empty() {
        format!("{app}/models")
    } else {
        format!("{app}/models?{}", query.join("&"))
    }
}

/// Sets or clears the per-request cap.
pub fn cap(settings: &mut Settings, value: Option<String>) -> Result<()> {
    match value.as_deref() {
        None => match settings.config.cap_usd {
            Some(cap) => println!("{} per request", usd(cap)),
            None => println!("no cap (Auto still gets $1.00)"),
        },
        Some("off" | "none") => {
            settings.config.cap_usd = None;
            settings.save()?;
            println!("cap removed");
        }
        Some(text) => {
            let cap: f64 = text
                .trim_start_matches('$')
                .parse()
                .with_context(|| format!("`{text}` is not a dollar amount"))?;
            if !cap.is_finite() || cap <= 0.0 {
                bail!("the cap must be more than $0");
            }
            settings.config.cap_usd = Some(cap);
            settings.save()?;
            println!(
                "{} each request may cost at most {}; the exchange refuses a request whose worst case is higher",
                style("✓").green().bold(),
                usd(cap)
            );
            settings.print_saved();
        }
    }
    Ok(())
}

/// Whether the saved rules ask for zero data retention. The router default is
/// `none`, so only an explicit `allowed` turns it off.
fn zdr_on(rules: Option<&str>) -> bool {
    rules::read(rules)
        .ok()
        .and_then(|rules| rules.get(rules::RETENTION).cloned())
        .is_none_or(|policy| policy != "allowed")
}

/// Returns the saved rules with the retention rule changed and every other rule
/// kept. `on` removes the rule, because `none` is the router default.
fn with_zdr(rules: Option<&str>, on: bool) -> Result<Option<String>> {
    let policy = (!on).then(|| "allowed".into());
    rules::set(rules, rules::RETENTION, policy)
}

/// Shows, turns on or turns off zero data retention. `on` is the router
/// default, so it removes the saved rule. `off` lets a request use providers
/// that may keep content.
pub fn zdr(settings: &mut Settings, value: Option<String>) -> Result<()> {
    let on = match value.as_deref().map(str::trim) {
        None => {
            println!(
                "{}",
                if zdr_on(settings.config.rules.as_deref()) {
                    "on: requests use only providers that keep no content"
                } else {
                    "off: requests may use providers that keep content"
                }
            );
            return Ok(());
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => bail!("`{other}` is not `on` or `off`"),
    };
    settings.config.rules = with_zdr(settings.config.rules.as_deref(), on)?;
    settings.save()?;
    println!(
        "{} {}",
        style("✓").green().bold(),
        if on {
            "zero data retention is on; requests use only providers that keep no content"
        } else {
            "zero data retention is off; requests may use providers that keep content"
        }
    );
    settings.print_saved();
    Ok(())
}

#[cfg(test)]
mod page_tests {
    use super::*;

    #[test]
    fn the_models_page_address_carries_the_filter_and_the_search() {
        assert_eq!(
            models_page_url("https://a.test", None, None),
            "https://a.test/models"
        );
        assert_eq!(
            models_page_url("https://a.test", Some("cost_tier=low"), Some("qwen 3")),
            "https://a.test/models?cost_tier=low&q=qwen%203"
        );
    }

    #[test]
    fn the_flags_save_only_the_models_they_name() {
        let dir = tempfile::tempdir().unwrap();
        let config = crate::config::Config {
            model: Some("glm-5.3".to_string()),
            auto_mode_model: Some("claude-haiku-5-5".to_string()),
            ..Default::default()
        };
        let mut s = Settings::resolve(config, dir.path().join("config.toml"), |_| None);
        models(&mut s, None, Some("kimi".to_string()), None).unwrap();
        assert_eq!(s.config.model.as_deref(), Some("glm-5.3"));
        assert_eq!(s.config.subagent_model.as_deref(), Some("kimi-k3.1-pro"));
        assert_eq!(
            s.config.auto_mode_model.as_deref(),
            Some("claude-haiku-5-5")
        );
        models(
            &mut s,
            Some("opus".to_string()),
            None,
            Some("off".to_string()),
        )
        .unwrap();
        assert_eq!(s.config.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(s.config.auto_mode_model, None);
        let saved = crate::config::Config::load(&s.path).unwrap();
        assert_eq!(saved.subagent_model.as_deref(), Some("kimi-k3.1-pro"));
    }

    #[test]
    fn each_slot_saves_its_own_field_and_an_alias_as_its_id() {
        let mut s = Settings::resolve(crate::config::Config::default(), "c".into(), |_| None);
        set_model(&mut s, ModelSlot::Primary, "kimi").unwrap();
        set_model(&mut s, ModelSlot::Subagent, "auto:economy").unwrap();
        set_model(&mut s, ModelSlot::AutoMode, "haiku").unwrap();
        assert_eq!(s.config.model.as_deref(), Some("kimi-k3.1-pro"));
        assert_eq!(
            s.config.subagent_model.as_deref(),
            Some("architect.auto:economy")
        );
        assert_eq!(
            s.config.auto_mode_model.as_deref(),
            Some("claude-haiku-5-5")
        );
        assert_eq!(s.model_of(ModelSlot::AutoMode), Some("claude-haiku-5-5"));
        assert_eq!(
            set_model(&mut s, ModelSlot::AutoMode, "default").unwrap(),
            None
        );
        assert_eq!(s.config.auto_mode_model, None);
        assert_eq!(s.model_of(ModelSlot::AutoMode), None);
        assert_eq!(s.config.model.as_deref(), Some("kimi-k3.1-pro"));
    }

    #[test]
    fn zdr_refuses_saved_rules_that_are_not_an_object() {
        assert!(with_zdr(Some("[1]"), false).is_err());
    }
}
