//! `arc workspace`: the saved workspaces and the one that is active, and the
//! balance and the usage of the active workspace.

use super::{explain, session};
use crate::config::{Config, Settings, WorkspaceLabel};
use crate::session::now_secs;
use crate::ui::{interactive, table, usd};
use anyhow::{Result, bail};
use console::style;
use dialoguer::{Select, theme::ColorfulTheme};

/// The UTC date of a unix time, as `YYYY-MM-DD`.
fn utc_date(secs: u64) -> String {
    let days = (secs / 86400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Today's UTC date, as `YYYY-MM-DD`.
pub fn today() -> String {
    utc_date(now_secs())
}

/// What a workspace has on this machine.
struct Standing {
    workspace: String,
    shown: String,
    active: bool,
    token: Option<String>,
    key: bool,
}

/// How a token reads in a list: its rights and its last day, or `expired`.
fn token_words(scopes: &[crate::api::Scope], expires_at: Option<&str>, today: &str) -> String {
    let rights = super::scope_names(scopes);
    match expires_at.and_then(|t| t.get(..10)) {
        Some(day) if day < today => "expired".to_string(),
        Some(day) => format!("{rights} · until {day}"),
        None => rights,
    }
}

fn standings(config: &Config) -> Vec<Standing> {
    let today = today();
    let active = config.active_workspace();
    let mut rows: Vec<Standing> = config
        .known_workspaces()
        .into_iter()
        .map(|workspace| {
            let is_active_token = config.cli_workspace.as_deref() == Some(workspace.as_str());
            let token = if is_active_token && config.cli_token.is_some() {
                Some(token_words(
                    &config.cli_scopes,
                    config.cli_expires_at.as_deref(),
                    &today,
                ))
            } else {
                config
                    .cli_sessions
                    .get(&workspace)
                    .map(|saved| token_words(&saved.scopes, saved.expires_at.as_deref(), &today))
            };
            let key = config.workspace_keys.contains_key(&workspace)
                || (config.api_key.is_some()
                    && config.api_key_workspace.as_deref() == Some(workspace.as_str()));
            Standing {
                shown: config.workspace_display(&workspace),
                active: active == Some(workspace.as_str()),
                workspace,
                token,
                key,
            }
        })
        .collect();
    rows.sort_by_cached_key(|r| (!r.active, r.shown.to_lowercase()));
    rows
}

/// Prints the workspaces that this computer is signed in to.
pub fn workspace_list(settings: &Settings, json: bool) -> Result<()> {
    let rows = standings(&settings.config);
    if json {
        let list: Vec<_> = rows
            .iter()
            .map(|r| {
                serde_json::json!({
                    "workspace": r.workspace,
                    "label": r.shown,
                    "active": r.active,
                    "token": r.token,
                    "key": r.key,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&list)?);
        return Ok(());
    }
    if rows.is_empty() {
        println!("not signed in to any workspace: run `arc login`");
        return Ok(());
    }
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                if r.active {
                    style("●").green().to_string()
                } else {
                    " ".to_string()
                },
                if r.active {
                    style(&r.shown).bold().to_string()
                } else {
                    r.shown.clone()
                },
                style(&r.workspace).dim().to_string(),
                r.token.clone().unwrap_or_else(|| "no sign-in".to_string()),
                if r.key { "key saved" } else { "no key" }.to_string(),
            ]
        })
        .collect();
    println!(
        "{}",
        table(&["", "workspace", "handle", "sign-in", "agents"], &cells)
    );
    println!(
        "{}",
        style("arc workspace use <name> switches · arc login adds a workspace").dim()
    );
    Ok(())
}

/// Makes a saved workspace the active one. Without a name, a person at a
/// terminal picks from the list.
pub fn workspace_use(settings: &mut Settings, typed: Option<&str>) -> Result<()> {
    let workspace = match typed {
        Some(typed) => settings.config.find_workspace(typed)?,
        None => pick(&settings.config)?,
    };
    if settings.config.active_workspace() == Some(workspace.as_str()) {
        println!(
            "already in {}",
            style(settings.config.workspace_display(&workspace)).bold()
        );
        return Ok(());
    }
    settings.config.switch_to(&workspace)?;
    settings.save()?;
    println!(
        "{} now in {}",
        style("✓").green().bold(),
        style(settings.config.workspace_display(&workspace)).bold()
    );
    let signed_in = settings.config.cli_token.is_some();
    if !signed_in {
        println!(
            "{}",
            style("no sign-in for it: run `arc login` to manage keys and read the balance").dim()
        );
    }
    if settings.config.api_key.is_none() {
        println!(
            "{}",
            style("no API key for it: run `arc login` to make one, or `arc login --key`").dim()
        );
    }
    Ok(())
}

/// The workspace a person picks from the saved ones, the active one first.
pub fn pick(config: &Config) -> Result<String> {
    let rows = standings(config);
    if rows.is_empty() {
        bail!("not signed in to any workspace: run `arc login`");
    }
    if !interactive() {
        bail!("name a workspace, for example `arc workspace use acme`: see `arc workspace list`");
    }
    let labels: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{}  {}",
                r.shown,
                style(if r.active {
                    "active"
                } else {
                    r.workspace.as_str()
                })
                .dim()
            )
        })
        .collect();
    let default = rows.iter().position(|r| r.active).unwrap_or(0);
    let Some(index) = Select::with_theme(&ColorfulTheme::default())
        .with_prompt("Switch to which workspace? (esc to cancel)")
        .items(&labels)
        .default(default)
        .interact_opt()?
    else {
        bail!("cancelled");
    };
    Ok(rows[index].workspace.clone())
}

/// The workspace a person picks from the saved ones, with a last row that signs
/// in to another. `None` is that row. The active workspace is the default.
pub fn pick_or_add(config: &Config, prompt: &str) -> Result<Option<String>> {
    let rows = standings(config);
    let mut labels: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{}  {}",
                r.shown,
                style(if r.active {
                    "active"
                } else {
                    r.workspace.as_str()
                })
                .dim()
            )
        })
        .collect();
    labels.push(format!("{}", style("+ Sign in to another workspace").dim()));
    let default = rows.iter().position(|r| r.active).unwrap_or(0);
    let Some(index) = Select::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(&labels)
        .default(default)
        .interact_opt()?
    else {
        bail!("cancelled");
    };
    Ok(rows.get(index).map(|r| r.workspace.clone()))
}

/// Asks the account gateway for the name of the active workspace when the
/// file has none, which is so for a sign-in made before the file kept names.
/// Returns whether the file changed. A failure is not worth an error: the
/// handle shows in place of the name.
pub async fn refresh_label(settings: &mut Settings) -> bool {
    let Some(workspace) = settings.config.cli_workspace.clone() else {
        return false;
    };
    if settings.config.cli_token.is_none()
        || settings.config.workspace_labels.contains_key(&workspace)
        || settings.switched
    {
        return false;
    }
    let Ok((account, token)) = session(settings) else {
        return false;
    };
    let named = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        account.workspace_name(token),
    )
    .await;
    let Ok(Ok(name)) = named else {
        return false;
    };
    settings
        .config
        .workspace_labels
        .insert(workspace, WorkspaceLabel::from(name));
    settings.save().is_ok()
}

/// Prints the provider sign-in, if there is one. It can be for another
/// workspace than the one that commands act in.
fn print_provider(config: &Config) {
    if let Some(provider) = &config.provider_session {
        println!(
            "  provider {} · {}",
            config.workspace_display(&provider.workspace),
            token_words(
                &provider.token.scopes,
                provider.token.expires_at.as_deref(),
                &today()
            )
        );
    }
}

/// Prints where commands act now and what the person can do there.
pub async fn whoami(settings: &mut Settings, json: bool) -> Result<()> {
    refresh_label(settings).await;
    let config = &settings.config;
    let workspace = config.active_workspace();
    if json {
        println!(
            "{}",
            serde_json::json!({
                "workspace": workspace,
                "label": settings.workspace_display(),
                "signed_in": config.cli_token.is_some(),
                "scopes": config.cli_scopes,
                "expires_at": config.cli_expires_at,
                "key": settings.api_key.is_some(),
                "key_from_env": settings.key_from_env,
                "provider": config.provider_session.as_ref().map(|provider| serde_json::json!({
                    "workspace": provider.workspace,
                    "label": config.workspace_display(&provider.workspace),
                    "expires_at": provider.token.expires_at,
                })),
            })
        );
        return Ok(());
    }
    let Some(shown) = settings.workspace_display() else {
        if settings.api_key.is_some() {
            println!("an API key is set, and no workspace is known for it");
        } else {
            println!("not signed in: run `arc login`");
        }
        print_provider(config);
        return Ok(());
    };
    println!("{}", style(shown).bold());
    let today = today();
    match &config.cli_token {
        Some(_) => println!(
            "  sign-in  {}",
            token_words(&config.cli_scopes, config.cli_expires_at.as_deref(), &today)
        ),
        None => println!("  sign-in  none"),
    }
    let key = match (settings.key_from_env, settings.api_key.is_some()) {
        (true, _) => "from ARCHITECT_API_KEY",
        (false, true) => "saved",
        (false, false) => "none",
    };
    println!("  key      {key}");
    print_provider(config);
    let others = config.known_workspaces().len().saturating_sub(1);
    if others > 0 {
        println!(
            "{}",
            style(format!(
                "{others} other workspace{} saved: `arc workspace use`",
                if others == 1 { "" } else { "s" }
            ))
            .dim()
        );
    }
    Ok(())
}

/// Prints the money of the workspace.
pub async fn workspace_balance(settings: &Settings, json: bool) -> Result<()> {
    let (account, token) = session(settings)?;
    let balance = account.balance(token).await.map_err(explain)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&balance)?);
        return Ok(());
    }
    if let Some(shown) = settings.workspace_display() {
        println!("{}", style(shown).bold());
    }
    let paper = if balance.paper == Some(true) {
        " (demonstration money)"
    } else {
        ""
    };
    let rows = vec![
        vec!["available".into(), usd(balance.available)],
        vec!["held".into(), usd(balance.held)],
        vec!["deposited".into(), usd(balance.deposited)],
        vec!["credited".into(), usd(balance.credited)],
        vec!["withdrawn".into(), usd(balance.withdrawn)],
        vec!["spent".into(), usd(balance.spent)],
    ];
    println!("{}{paper}", table(&["balance", "usd"], &rows));
    Ok(())
}

/// Prints what the workspace spent per model in the last `days` UTC days.
pub async fn workspace_usage(settings: &Settings, days: u32, json: bool) -> Result<()> {
    let (account, token) = session(settings)?;
    let usage = account.usage(token, days).await.map_err(explain)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&usage)?);
        return Ok(());
    }
    println!(
        "{} job{}, {} in, {} out, {} in the last {} day{}",
        usage.jobs,
        if usage.jobs == 1 { "" } else { "s" },
        usage.tokens_in,
        usage.tokens_out,
        style(usd(usage.charged_usd)).bold(),
        usage.window_days,
        if usage.window_days == 1 { "" } else { "s" },
    );
    if usage.models.is_empty() {
        return Ok(());
    }
    let rows: Vec<Vec<String>> = usage
        .models
        .iter()
        .map(|m| {
            vec![
                m.model.clone(),
                m.jobs.to_string(),
                m.tokens_in.to_string(),
                m.tokens_out.to_string(),
                usd(m.charged_usd),
            ]
        })
        .collect();
    println!(
        "\n{}",
        table(&["model", "jobs", "in", "out", "charged"], &rows)
    );
    Ok(())
}
