//! `arc setup`: one guided pass over sign-in, the default agent, the
//! ranking, the cap, the MCP server and the project file. Each step calls the
//! command that does the same work alone, so the wizard has no rules of its own.

use super::mcp::{self, Client};
use super::{BrowserLogin, cap, init, login_browser};
use crate::config::Settings;
use crate::harness::{self, Kind, Tool};
use crate::{key_check, options, ui};
use anyhow::{Result, bail};
use console::style;
use dialoguer::{Confirm, MultiSelect, Select, theme::ColorfulTheme};

/// The caps the wizard offers. A person who wants another value runs
/// `arc cap`.
const CAPS: &[(&str, &str)] = &[
    ("0.25", "$0.25 per request"),
    ("0.50", "$0.50 per request"),
    ("1", "$1.00 per request"),
    ("5", "$5.00 per request"),
    ("off", "no cap (Auto still gets $1.00)"),
];

/// The terminal agents that `arc` starts and that `on_path` finds.
/// An agent that needs a one-time setup first is left out, because the wizard
/// cannot check that the setup is done.
fn installed_agents(on_path: impl Fn(&str) -> bool) -> Vec<&'static Tool> {
    harness::all()
        .iter()
        .copied()
        .filter(|tool| tool.kind == Kind::Launch)
        .filter(|tool| tool.program.is_some_and(&on_path))
        .collect()
}

fn step(number: usize, title: &str) {
    println!(
        "\n{} {}",
        style(format!("{number}.")).bold(),
        style(title).bold()
    );
}

fn done(text: impl std::fmt::Display) {
    println!("  {} {text}", style("✓").green());
}

pub async fn setup(settings: &mut Settings) -> Result<()> {
    if !ui::interactive() {
        bail!(
            "`arc setup` asks questions and needs a terminal. In a script, use `arc login --key`, `arc config` and `arc mcp`"
        );
    }
    let theme = ColorfulTheme::default();

    step(1, "Sign in");
    if settings.api_key.is_some() {
        done("a key is saved for this computer");
    } else {
        let login = BrowserLogin {
            write: false,
            keys: false,
            projects: false,
            open_browser: true,
            base_url: None,
            account_url: None,
            // None asks the sign-in flow to prompt the person for a label.
            key_name: None,
        };
        login_browser(settings, login).await?;
    }

    step(2, "Choose the agent that a bare `arc` starts");
    let agents = installed_agents(mcp::on_path);
    if agents.is_empty() {
        println!("  No coding agent found in PATH. `arc tools` lists the ones that work.");
    } else {
        let mut labels: Vec<&str> = agents.iter().map(|tool| tool.name).collect();
        labels.push("none: open the menu");
        let pick = Select::with_theme(&theme)
            .items(&labels)
            .default(0)
            .interact()?;
        let value = agents.get(pick).map_or("off", |tool| tool.id);
        done(options::set(settings, "tool", value)?);
        settings.save()?;
    }

    step(3, "Choose how offers rank");
    let ranks: Vec<String> = options::RANKS
        .iter()
        .map(|(name, what)| format!("{name}: {what}"))
        .collect();
    let default = options::RANKS
        .iter()
        .position(|(name, _)| Some(*name) == settings.config.rank.as_deref())
        .unwrap_or(1);
    let pick = Select::with_theme(&theme)
        .items(&ranks)
        .default(default)
        .interact()?;
    done(options::set(settings, "rank", options::RANKS[pick].0)?);
    settings.save()?;

    step(4, "Set the most one request may cost");
    let labels: Vec<&str> = CAPS.iter().map(|(_, label)| *label).collect();
    let pick = Select::with_theme(&theme)
        .items(&labels)
        .default(2)
        .interact()?;
    cap(settings, Some(CAPS[pick].0.to_string()))?;

    step(5, "Connect agents to the MCP server");
    let home = mcp::home()?;
    let open: Vec<Client> = Client::ALL
        .into_iter()
        .filter(|client| client.installed(&home) && !client.is_added(&home))
        .collect();
    if open.is_empty() {
        done("every agent found is connected, or none was found");
    } else {
        let labels: Vec<&str> = open.iter().map(|client| client.label()).collect();
        let picked = MultiSelect::with_theme(&theme)
            .with_prompt("Space selects, Enter confirms. The server lets agents buy images, speech and video")
            .items(&labels)
            .interact()?;
        for index in picked {
            mcp::setup(settings, open[index], false, false).await?;
        }
    }

    step(6, "Save the settings to this project");
    if settings.layer.is_some() {
        done("this folder already has a .arc/config.toml");
    } else if Confirm::with_theme(&theme)
        .with_prompt("Write .arc/config.toml here? It holds no key, so you can commit it")
        .default(false)
        .interact()?
    {
        done(format!(
            "saved {}",
            init::write_project(settings)?.display()
        ));
    }

    step(7, "Check the key");
    match key_check::checked_key(settings).await {
        Ok(_) => done("the exchange accepts the key"),
        Err(e) => bail!(
            "the exchange refused the check: {e:#}\nRun `arc doctor` to see the settings in use"
        ),
    }

    println!(
        "\nDone. Run `arc` to start{}.",
        match settings.config.tool.as_deref() {
            Some(tool) => format!(" {tool}"),
            None => " the menu".to_string(),
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {}
