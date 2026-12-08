//! `arc keys`: list, create and revoke API keys.

use super::{explain, keys_session};
use crate::api::{KeyScope, NewKey, Period};
use crate::config::Settings;
use crate::ui::{interactive, table, usd};
use anyhow::{Result, bail};
use console::style;
use dialoguer::{Confirm, Input, theme::ColorfulTheme};

pub async fn keys_list(settings: &Settings, all: bool, json: bool) -> Result<()> {
    let (account, token) = keys_session(settings)?;
    let keys = account.list_keys(token).await.map_err(explain)?;
    let keys: Vec<_> = keys
        .into_iter()
        .filter(|k| all || k.revoked_at.is_none())
        .collect();
    if json {
        println!("{}", serde_json::to_string_pretty(&keys)?);
        return Ok(());
    }
    if keys.is_empty() {
        println!("no keys. Make one with `arc keys create`");
        return Ok(());
    }
    let day = |t: &Option<String>| {
        t.as_deref()
            .and_then(|t| t.get(..10))
            .unwrap_or("-")
            .to_string()
    };
    let rows: Vec<Vec<String>> = keys
        .iter()
        .map(|k| {
            let limit = match (k.spend_limit_usd, &k.spend_limit_period) {
                (Some(usd_limit), Some(period)) => format!("{}/{period}", usd(usd_limit)),
                (Some(usd_limit), None) => usd(usd_limit),
                _ => "-".into(),
            };
            let name = if k.revoked_at.is_some() {
                format!("{} (revoked)", k.name)
            } else {
                k.name.clone()
            };
            vec![
                k.key_id.clone(),
                name,
                k.permissions.label().into(),
                day(&Some(k.created_at.clone())),
                day(&k.last_used_at),
                day(&k.expires_at),
                limit,
                usd(k.spend_usd),
            ]
        })
        .collect();
    println!(
        "{}",
        table(
            &[
                "id",
                "name",
                "scope",
                "created",
                "last used",
                "expires",
                "limit",
                "spent"
            ],
            &rows
        )
    );
    Ok(())
}

pub struct CreateKey {
    pub name: Option<String>,
    pub scope: KeyScope,
    pub expires_days: Option<u32>,
    pub spend_limit: Option<f64>,
    pub period: Option<Period>,
    pub save: bool,
    pub json: bool,
}

pub async fn keys_create(settings: &mut Settings, create: CreateKey) -> Result<()> {
    let name = match create.name {
        Some(name) => name,
        None if interactive() => Input::with_theme(&ColorfulTheme::default())
            .with_prompt("Key name")
            .default("arc-cli".to_string())
            .interact_text()?,
        None => bail!("give the key a name"),
    };
    if let Some(limit) = create.spend_limit
        && (!limit.is_finite() || limit <= 0.0)
    {
        bail!("a spend limit must be more than $0");
    }
    let issued = {
        let (account, token) = keys_session(settings)?;
        account
            .issue_key(
                token,
                &NewKey {
                    name: name.trim(),
                    scope: create.scope,
                    expires_in_days: create.expires_days,
                    spend_limit_usd: create.spend_limit,
                    spend_limit_period: create.period,
                    preset_constraint_slug: None,
                },
            )
            .await
            .map_err(explain)?
    };
    let save = create.save
        || (!create.json
            && interactive()
            && settings.config.api_key.is_none()
            && create.scope == KeyScope::Spend
            && Confirm::with_theme(&ColorfulTheme::default())
                .with_prompt("Use this key for coding agents (arc claude, arc codex …)?")
                .default(true)
                .interact()?);
    if save {
        let workspace = settings.config.cli_workspace.clone();
        settings.config.use_key(issued.api_key.clone(), workspace);
        settings.save()?;
    }
    if create.json {
        println!(
            "{}",
            serde_json::json!({ "key_id": issued.key_id, "api_key": issued.api_key, "saved": save })
        );
        return Ok(());
    }
    println!(
        "{} created {} ({})",
        style("✓").green().bold(),
        style(&name).bold(),
        issued.key_id
    );
    // A saved key is not printed, because a terminal keeps a scrollback. A key
    // that is not saved is printed once, so the person can copy it.
    if save {
        println!(
            "Saved to {}. Coding agents use it now. The key is not shown. `--json` prints it.",
            settings.path.display()
        );
    } else {
        println!("\n  {}\n", style(&issued.api_key).bold());
        println!(
            "{}",
            style("This is the only time the key is shown.").yellow()
        );
    }
    Ok(())
}

/// Revokes the key that the person picks from the list of active keys.
pub async fn keys_revoke_pick(settings: &Settings) -> Result<()> {
    let (account, token) = keys_session(settings)?;
    let keys: Vec<_> = account
        .list_keys(token)
        .await
        .map_err(explain)?
        .into_iter()
        .filter(|k| k.revoked_at.is_none())
        .collect();
    if keys.is_empty() {
        println!("no keys to revoke");
        return Ok(());
    }
    let labels: Vec<String> = keys
        .iter()
        .map(|k| {
            let used = k.last_used_at.as_deref().and_then(|t| t.get(..10));
            format!(
                "{}  {}  {}",
                k.name,
                style(&k.key_id).dim(),
                style(used.map_or("never used".to_string(), |d| format!("used {d}"))).dim()
            )
        })
        .collect();
    let theme = dialoguer::theme::ColorfulTheme::default();
    let Some(index) = dialoguer::Select::with_theme(&theme)
        .with_prompt("Revoke which key? (esc to cancel)")
        .items(&labels)
        .default(0)
        .interact_opt()?
    else {
        return Ok(());
    };
    let key = &keys[index];
    if !dialoguer::Confirm::with_theme(&theme)
        .with_prompt(format!("Revoke {}? This cannot be undone", key.name))
        .default(false)
        .interact()?
    {
        return Ok(());
    }
    keys_revoke(settings, &key.key_id).await
}

pub async fn keys_revoke(settings: &Settings, key_id: &str) -> Result<()> {
    let (account, token) = keys_session(settings)?;
    account.revoke_key(token, key_id).await.map_err(explain)?;
    println!("{} revoked {key_id}", style("✓").green().bold());
    if settings
        .config
        .api_key
        .as_deref()
        .is_some_and(|key| key.contains(&format!("-{key_id}-")))
    {
        println!(
            "{}",
            style("That was the key saved for coding agents. Run `arc login` for a new one.")
                .yellow()
        );
    }
    Ok(())
}
