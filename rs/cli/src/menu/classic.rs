//! The menu that `arc` shows when it gets no command.

use crate::api::{KeyScope, Scope};
use crate::commands::{self, BrowserLogin, CreateKey};
use crate::config::Settings;
use crate::install;
use crate::launch::{self, Request};
use crate::menu::banner;
use crate::models::picker;
use crate::options;
use crate::session;
use anyhow::Result;
use console::{Term, style};
use dialoguer::{Confirm, Select, theme::ColorfulTheme};

/// What a row of the main menu does.
#[derive(Clone, Copy)]
enum Main {
    Resume,
    Start,
    Models,
    Workspace,
    Keys,
    Mcp,
    Settings,
    Connect,
    Account,
    Quit,
}

pub async fn run(settings: &mut Settings) -> Result<()> {
    banner::play();
    println!("{}", style("The auction exchange for LLM inference").dim());
    let theme = ColorfulTheme::default();
    loop {
        println!("\n{}", headline(settings));
        let mut rows: Vec<(Main, String, String)> = vec![];
        if let Some((tool, hint)) = session::resume_candidate(settings) {
            let label = format!("{} {}", tool.caps.resume_verb(), tool.name);
            rows.push((Main::Resume, label, hint));
        }
        let fixed = [
            (Main::Start, "Start a coding agent", "installed tools first"),
            (
                Main::Models,
                "Search models",
                "all models, filters, pick the default",
            ),
            (
                Main::Workspace,
                "Workspace",
                "balance, usage, recent jobs, request cap",
            ),
            (Main::Keys, "API keys", "list, create, revoke"),
            (
                Main::Mcp,
                "MCP",
                "connect Claude Code, Codex, Cursor or OpenCode",
            ),
            (
                Main::Settings,
                "Settings",
                "ranking, effort, first-token limit, context, menu",
            ),
            (
                Main::Connect,
                "Connect an app or SDK",
                "Cursor, Cline, OpenAI SDK, …",
            ),
            (Main::Account, "Account", "sign in, save a key, sign out"),
            (Main::Quit, "Quit", ""),
        ];
        rows.extend(
            fixed
                .iter()
                .map(|(m, n, h)| (*m, n.to_string(), h.to_string())),
        );
        let labels: Vec<(&str, &str)> = rows
            .iter()
            .map(|(_, n, h)| (n.as_str(), h.as_str()))
            .collect();
        let Some(choice) = menu(&theme, None, &labels, 0)? else {
            return Ok(());
        };
        let action = rows[choice].0;
        // A failed action returns to the menu: a flaky network should not end the session.
        let outcome = match action {
            Main::Resume => resume(settings).await,
            Main::Start => launch_agent(settings, &theme).await,
            Main::Models => models_menu(settings, &theme).await,
            Main::Workspace => workspace_menu(settings, &theme).await,
            Main::Keys => keys_menu(settings, &theme).await,
            Main::Mcp => mcp_menu(settings, &theme).await,
            Main::Settings => options::run(settings, None, None, false).await,
            Main::Connect => commands::connect(settings, None, None, None, None),
            Main::Account => account_menu(settings, &theme).await,
            Main::Quit => return Ok(()),
        };
        if let Err(e) = outcome {
            eprintln!("{} {e:#}", style("error:").red().bold());
        }
    }
}

/// Starts the tool of the last session with the saved settings.
async fn resume(settings: &Settings) -> Result<()> {
    launch::run(settings, launch::resume_request(settings)?).await?;
    Ok(())
}

/// Offers the browser sign-in when the token is missing or lacks the scope,
/// and says whether the person can go on. The person lands back on the
/// screen they asked for, not on the main menu.
async fn ensure_signed_in(
    settings: &mut Settings,
    theme: &ColorfulTheme,
    keys: bool,
) -> Result<bool> {
    let signed = settings.config.cli_token.is_some();
    let scoped = !keys || settings.config.cli_scopes.contains(&Scope::Keys);
    if signed && scoped {
        return Ok(true);
    }
    let reason = if keys {
        "Managing keys needs a browser sign-in. Sign in now?"
    } else {
        "This needs a browser sign-in. Sign in now?"
    };
    if !Confirm::with_theme(theme)
        .with_prompt(reason)
        .default(true)
        .interact()?
    {
        return Ok(false);
    }
    commands::login_browser(
        settings,
        BrowserLogin {
            write: false,
            keys,
            projects: false,
            open_browser: true,
            base_url: None,
            account_url: None,
            // None here lets `login_browser` ask the person for a label and
            // name the key `arc [label] <stamp>`, so a workspace can tell
            // whose sign-in made each key.
            key_name: None,
        },
    )
    .await?;
    Ok(settings.config.cli_token.is_some())
}

/// A list of `(name, hint)` rows. Esc returns `None`. The caller adds its own
/// last row, `Back` or `Quit`, and it counts as an ordinary choice.
fn menu(
    theme: &ColorfulTheme,
    prompt: Option<&str>,
    items: &[(&str, &str)],
    default: usize,
) -> Result<Option<usize>> {
    let width = items
        .iter()
        .map(|(name, _)| name.chars().count())
        .max()
        .unwrap_or(0);
    let rows: Vec<String> = items
        .iter()
        .map(|(name, hint)| {
            let pad = " ".repeat(width - name.chars().count());
            if hint.is_empty() {
                (*name).to_string()
            } else {
                format!("{name}{pad}  {}", style(hint).dim())
            }
        })
        .collect();
    let mut select = Select::with_theme(theme).items(rows).default(default);
    if let Some(prompt) = prompt {
        select = select.with_prompt(prompt);
    }
    Ok(select.interact_opt()?)
}

/// Waits for a key, so the output of an action stays on screen before the menu returns.
fn pause() {
    println!("{}", style("press any key to go back").dim());
    let _ = Term::stdout().read_key();
}

async fn mcp_menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    loop {
        let rows = crate::menu::tui::read_mcp();
        let names: Vec<String> = rows
            .iter()
            .map(|r| r.client.label().to_string())
            .chain(["Back".to_string()])
            .collect();
        let hints: Vec<&str> = rows
            .iter()
            .map(|r| match (r.added, r.installed) {
                (true, _) => "connected, Enter connects it again",
                (false, true) => "not connected",
                (false, false) => "not found",
            })
            .chain([""])
            .collect();
        let items: Vec<(&str, &str)> = names
            .iter()
            .map(String::as_str)
            .zip(hints.iter().copied())
            .collect();
        let Some(choice) = menu(theme, Some("MCP"), &items, 0)? else {
            return Ok(());
        };
        let Some(row) = rows.get(choice) else {
            return Ok(());
        };
        if let Err(e) = commands::mcp::setup(settings, row.client, false, false).await {
            eprintln!("{} {e:#}", style("error:").red().bold());
        }
        pause();
    }
}

async fn models_menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let items = [
        (
            "All models",
            "every model on the exchange, pick the default",
        ),
        (
            "Filtered models",
            "only the models that pass the saved filter",
        ),
        ("Apply filters", "choose filters one at a time"),
        ("Clear filters", "coding agents see every model"),
        (
            "Open the models page",
            "in the browser, with the saved filter",
        ),
        ("Back", ""),
    ];
    while let Some(choice) = menu(theme, Some("Search models"), &items, 0)? {
        let outcome = match choice {
            0 | 1 => {
                picker::run(
                    settings,
                    picker::Query {
                        unfiltered: choice == 0,
                        ..picker::Query::default()
                    },
                )
                .await
            }
            2 => commands::model_apply(settings, &[]).await,
            3 => commands::model_apply(settings, &["off".to_string()]).await,
            4 => commands::model_open(settings, None, true),
            _ => return Ok(()),
        };
        report(outcome);
    }
    Ok(())
}

async fn workspace_menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let items = [
        ("Balance", "available, held, spent"),
        ("Usage", "spend per model"),
        ("Recent jobs", "pick a settled job and read it"),
        ("Request cap", "the most one request may cost"),
        ("Back", ""),
    ];
    while let Some(choice) = menu(theme, Some("Workspace"), &items, 0)? {
        if matches!(choice, 0 | 1) && !ensure_signed_in(settings, theme, false).await? {
            continue;
        }
        let outcome = match choice {
            0 => commands::workspace_balance(settings, false).await,
            1 => usage(settings, theme).await,
            2 => {
                let request = commands::Jobs {
                    job_id: None,
                    days: commands::DEFAULT_JOB_DAYS,
                    limit: 25,
                    json: false,
                };
                commands::jobs(settings, request).await
            }
            3 => request_cap(settings, theme),
            _ => return Ok(()),
        };
        let failed = outcome.is_err();
        report(outcome);
        if matches!(choice, 0 | 1 | 3) && !failed {
            pause();
        }
    }
    Ok(())
}

async fn usage(settings: &Settings, theme: &ColorfulTheme) -> Result<()> {
    let windows = [
        ("Today", 1),
        ("7 days", 7),
        ("30 days", 30),
        ("90 days", 90),
    ];
    let labels: Vec<_> = windows.iter().map(|(label, _)| *label).collect();
    let Some(index) = Select::with_theme(theme)
        .with_prompt("Usage over")
        .items(labels)
        .default(1)
        .interact_opt()?
    else {
        return Ok(());
    };
    commands::workspace_usage(settings, windows[index].1, false).await
}

fn request_cap(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    const PRESETS: [&str; 6] = ["0.10", "0.25", "0.50", "1.00", "2.00", "5.00"];
    commands::cap(settings, None)?;
    let mut items: Vec<String> = PRESETS
        .iter()
        .map(|p| format!("${p} per request"))
        .collect();
    items.push("Remove the cap".to_string());
    items.push("Keep it as it is".to_string());
    let keep = items.len() - 1;
    let Some(choice) = Select::with_theme(theme)
        .with_prompt("Request cap")
        .items(&items)
        .default(keep)
        .interact_opt()?
    else {
        return Ok(());
    };
    match choice {
        i if i == keep => Ok(()),
        i if i == PRESETS.len() => commands::cap(settings, Some("off".to_string())),
        i => commands::cap(settings, Some(PRESETS[i].to_string())),
    }
}

async fn account_menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let items = [
        ("Sign in with the browser", "manage the workspace from here"),
        ("Save an API key", "for coding agents"),
        ("Sign out", "remove the saved key and token"),
        ("Back", ""),
    ];
    while let Some(choice) = menu(theme, Some("Account"), &items, 0)? {
        let outcome = match choice {
            0 => sign_in(settings, theme).await,
            1 => commands::login_key(settings, None, None),
            2 => commands::logout(settings, None),
            _ => return Ok(()),
        };
        report(outcome);
    }
    Ok(())
}

fn report(outcome: Result<()>) {
    if let Err(e) = outcome {
        eprintln!("{} {e:#}", style("error:").red().bold());
    }
}

fn headline(settings: &Settings) -> String {
    let key = if settings.api_key.is_some() {
        "key saved"
    } else {
        "no key"
    };
    let account = match &settings.config.cli_workspace {
        Some(workspace) if settings.config.cli_token.is_some() => {
            format!("signed in to {workspace}")
        }
        _ => "not signed in".to_string(),
    };
    format!("{} · {key} · {account}", style(settings.model()).bold())
}

async fn launch_agent(settings: &Settings, theme: &ColorfulTheme) -> Result<()> {
    let tools = session::startable();
    let rows: Vec<(String, String)> = tools
        .iter()
        .map(|(tool, installed)| {
            let hint = if *installed {
                style("✓ installed").green().to_string()
            } else {
                style(format!(
                    "not installed · {}",
                    tool.install()
                        .unwrap_or("see its documentation")
                        .lines()
                        .next()
                        .unwrap_or("")
                ))
                .dim()
                .to_string()
            };
            (tool.name.to_string(), hint)
        })
        .collect();
    let labels: Vec<(&str, &str)> = rows.iter().map(|(n, h)| (n.as_str(), h.as_str())).collect();
    let Some(index) = menu(theme, Some("Which agent?"), &labels, 0)? else {
        return Ok(());
    };
    let (tool, installed) = tools[index];
    if !installed {
        let Some(how) = tool.install() else {
            println!("{} is not installed. See its documentation.", tool.name);
            return Ok(());
        };
        println!("{} is not installed. It would run:\n{how}", tool.name);
        let install = Confirm::with_theme(theme)
            .with_prompt(format!("Install {} now?", tool.name))
            .default(true)
            .interact()?;
        if !install {
            return Ok(());
        }
        if let Err(e) = install::run(tool).await {
            report(Err(e));
            return Ok(());
        }
    }
    let proceed = Confirm::with_theme(theme)
        .with_prompt(format!("Start {} on {}?", tool.name, settings.model()))
        .default(true)
        .interact()?;
    if !proceed {
        return Ok(());
    }
    launch::run(settings, Request::new(tool)).await?;
    Ok(())
}

async fn keys_menu(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    if !ensure_signed_in(settings, theme, true).await? {
        return Ok(());
    }
    let items = [
        ("List keys", ""),
        ("Create a key", ""),
        ("Revoke a key", ""),
        ("Back", ""),
    ];
    let Some(choice) = menu(theme, Some("API keys"), &items, 0)? else {
        return Ok(());
    };
    match choice {
        3 => Ok(()),
        0 => commands::keys_list(settings, false, false).await,
        1 => {
            commands::keys_create(
                settings,
                CreateKey {
                    name: None,
                    scope: KeyScope::Spend,
                    expires_days: None,
                    spend_limit: None,
                    period: None,
                    save: false,
                    json: false,
                },
            )
            .await
        }
        _ => commands::keys_revoke_pick(settings).await,
    }
}

async fn sign_in(settings: &mut Settings, theme: &ColorfulTheme) -> Result<()> {
    let keys = Confirm::with_theme(theme)
        .with_prompt(
            "Allow the token to list, create and revoke API keys? (you sign in again, then choose the lifetime; the default is 1 day)",
        )
        .default(true)
        .interact()?;
    commands::login_browser(
        settings,
        BrowserLogin {
            write: false,
            keys,
            projects: false,
            open_browser: true,
            base_url: None,
            account_url: None,
            // None here lets `login_browser` ask the person for a label.
            key_name: None,
        },
    )
    .await
}
