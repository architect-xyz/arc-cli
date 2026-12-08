//! `arc project`: links a folder to a project of the exchange.

use super::BrowserLogin;
use super::login::sign_in_browser;
use crate::api::{Account, ApiError, KeyScope, NewKey, NewProject, Period, ProjectSummary, Scope};
use crate::config::{ProjectKey, Settings};
use crate::record::link::{self, Setup};
use crate::ui::interactive;
use anyhow::{Context, Result, bail};
use console::style;
use dialoguer::{Confirm, Input, Select, theme::ColorfulTheme};
use serde_json::json;

pub fn link(slug: &str, tag: Option<&str>) -> Result<()> {
    let link = link::make(slug, tag)?;
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    let path = link::save(&dir, link.clone())?;
    println!(
        "{} linked to the project {} (cost tag {})",
        style("✓").green().bold(),
        style(&link.slug).bold(),
        link.tag
    );
    println!("  saved in {}", path.display());
    println!(
        "  Each `arc <tool>` run in this folder sends `x-architect-tag: {}`, so its calls count toward the project.",
        link.tag
    );
    println!(
        "  Create the project in the console first. A call keeps its tag even if the project does not exist yet."
    );
    Ok(())
}

pub fn unlink() -> Result<()> {
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    match link::remove(&dir)? {
        Some(path) => println!(
            "{} removed the project link from {}",
            style("✓").green().bold(),
            path.display()
        ),
        None => println!("this folder has no project link"),
    }
    Ok(())
}

pub fn show(settings: &Settings, json: bool) -> Result<()> {
    let link = link::resolve(settings, None)?;
    if json {
        let value = link.map_or(json!(null), |l| json!({ "slug": l.slug, "tag": l.tag }));
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    match link {
        Some(l) => println!("project {} (cost tag {})", style(&l.slug).bold(), l.tag),
        None => println!("this folder has no project link. Run `arc project link <slug>`."),
    }
    Ok(())
}

/// What `arc project init` was given.
pub struct Init {
    /// The name of a new project, or the address of an existing one with `existing`.
    pub name: Option<String>,
    pub existing: bool,
    pub no_open: bool,
}

/// The address that the app gives a project of this name.
pub fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').chars().take(63).collect()
}

fn step(number: u8, text: &str) {
    println!(
        "\n{} {}",
        style(format!("{number}.")).color256(crate::ui::BLUE).bold(),
        style(text).bold()
    );
}

/// Sets this folder up for a project in one run: the workspace, the project,
/// an API key with limits, the recording choice and `.arc/config.toml`. The
/// file holds no secret, so a team can commit it, and `arc project init` in
/// a clone of the repository finishes what the second computer lacks.
pub async fn init(settings: &mut Settings, args: Init) -> Result<()> {
    if !interactive() {
        bail!(
            "`arc project init` asks questions, so it needs a terminal. In a script, use `arc project link <slug>`"
        );
    }
    let theme = ColorfulTheme::default();
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    let saved = link::resolve(settings, None)?;

    step(1, "Workspace");
    let can_set_up = |settings: &Settings| {
        let scopes = &settings.config.cli_scopes;
        settings.config.cli_token.is_some()
            && scopes.contains(&Scope::Keys)
            && scopes.contains(&Scope::Projects)
    };
    let sign_in = |no_open: bool| BrowserLogin {
        write: false,
        keys: true,
        projects: true,
        open_browser: !no_open,
        base_url: None,
        account_url: None,
        key_name: None,
    };
    let pinned = settings.pinned_workspace().map(str::to_string);
    let workspace = if let Some(typed) = pinned {
        settings.config.find_workspace(&typed)?
    } else if settings.switched() {
        settings
            .config
            .active_workspace()
            .map(str::to_string)
            .context("`--workspace` names a workspace with no sign-in")?
    } else {
        let mut chosen = None;
        if !settings.config.known_workspaces().is_empty() {
            chosen = super::workspace::pick_or_add(
                &settings.config,
                "Which workspace is this project in? (esc to cancel)",
            )?;
        } else {
            println!(
                "No workspace is saved on this computer. The browser asks you to approve a token that can make projects and API keys."
            );
        }
        match chosen {
            Some(workspace) => workspace,
            None => {
                if !settings.config.known_workspaces().is_empty() {
                    println!(
                        "The browser asks you to approve a token that can make projects and API keys."
                    );
                }
                let (token, ..) = sign_in_browser(settings, &sign_in(args.no_open)).await?;
                token.workspace
            }
        }
    };
    if settings.config.active_workspace() != Some(workspace.as_str()) {
        settings.config.switch_to(&workspace)?;
        settings.save()?;
    }
    if !can_set_up(settings) {
        println!(
            "This sign-in cannot make projects or keys. The browser asks you to approve one that can."
        );
        sign_in_browser(settings, &sign_in(args.no_open)).await?;
    }
    let workspace = settings
        .config
        .active_workspace()
        .map(str::to_string)
        .unwrap_or(workspace);
    println!(
        "  {} {}",
        style("✓").green().bold(),
        style(settings.config.workspace_display(&workspace)).bold()
    );
    let (account, token) = {
        let (account, token) = super::session(settings)?;
        (account, token.to_string())
    };

    step(2, "Project");
    let link = match saved {
        Some(saved)
            if args.name.is_none()
                && Confirm::with_theme(&theme)
                    .with_prompt(format!("This folder is linked to {}. Keep it?", saved.slug))
                    .default(true)
                    .interact()? =>
        {
            saved
        }
        _ => choose_project(&account, &token, &theme, &args).await?,
    };
    println!(
        "  {} {} (cost tag {})",
        style("✓").green().bold(),
        style(&link.slug).bold(),
        link.tag
    );

    step(3, "API key");
    make_key(settings, &account, &token, &theme, &workspace, &link.slug).await;

    step(4, "Recording");
    println!(
        "{}",
        style("The config can say that this project records prompts. Each computer still shows the notice and asks for a typed yes.").dim()
    );
    let record = Confirm::with_theme(&theme)
        .with_prompt("Record the prompts of this project?")
        .default(false)
        .interact()?;

    let path = link::save_setup(
        &dir,
        Setup {
            link: link.clone(),
            workspace: Some(workspace),
            record: Some(record),
            settings: settings.config.project(),
        },
    )?;
    println!("\n{} saved {}", style("✓").green().bold(), path.display());
    println!(
        "  It holds no secret. Commit it. On another computer, run `arc project init` in a clone to sign in and make a key there.\n  `arc trust` allows the workspace that the file pins."
    );
    if record {
        super::record::enable(settings, Some(&link.slug))?;
    }
    println!("\nStart a tool in this folder: `arc claude`, `arc codex`.");
    Ok(())
}

/// Asks for a new project or one of the workspace's own, and returns its link.
/// The token makes the project, so the terminal is all that the person needs.
async fn choose_project(
    account: &Account,
    token: &str,
    theme: &ColorfulTheme,
    args: &Init,
) -> Result<crate::config::project::ProjectLink> {
    let projects = account.list_projects(token).await.map_err(super::explain)?;
    let existing = match (&args.name, args.existing) {
        (Some(slug), true) => Some(
            projects
                .iter()
                .find(|p| p.slug == slug_of(slug))
                .with_context(|| {
                    format!(
                        "this workspace has no project `{slug}`. Run `arc project init` to make one"
                    )
                })?,
        ),
        (Some(_), false) => None,
        (None, _) if projects.is_empty() => None,
        (None, _) => {
            let mut items = vec!["Create a new project".to_string()];
            items.extend(
                projects
                    .iter()
                    .map(|p| format!("{}  {}", p.name, style(&p.slug).dim())),
            );
            let at = Select::with_theme(theme)
                .with_prompt("Which project?")
                .items(&items)
                .default(0)
                .interact()?;
            at.checked_sub(1).map(|i| &projects[i])
        }
    };
    if let Some(project) = existing {
        return link_of(project);
    }
    let name = match &args.name {
        Some(name) => name.clone(),
        None => Input::with_theme(theme)
            .with_prompt("Name of the new project")
            .interact_text()?,
    };
    let slug = slug_of(&name);
    if slug.len() < 2 {
        bail!("`{name}` gives no usable address. Use a name with at least two letters or digits");
    }
    let slug = Input::<String>::with_theme(theme)
        .with_prompt("Address and cost tag")
        .default(slug)
        .interact_text()?;
    let made = account
        .create_project(
            token,
            &NewProject {
                name: name.trim(),
                slug: &slug,
                cost_tag: &slug,
            },
        )
        .await
        .map_err(
            |e| match e.downcast_ref::<ApiError>().map(|e| e.code.as_str()) {
                Some("cost_tag_taken" | "slug_taken") => anyhow::anyhow!(
                    "the address or cost tag `{slug}` is taken. Run again and pick another"
                ),
                _ => super::explain(e),
            },
        )?;
    println!(
        "  {} made the project {}",
        style("✓").green().bold(),
        style(&made.slug).bold()
    );
    link_of(&made)
}

fn link_of(project: &ProjectSummary) -> Result<crate::config::project::ProjectLink> {
    link::make(&project.slug, project.tags.first().map(String::as_str))
}

/// Offers a key for the project, with its limits. The key is saved for this
/// project: a run in a folder linked to it spends with this key. A failure is
/// a warning, so the file still gets written.
async fn make_key(
    settings: &mut Settings,
    account: &Account,
    token: &str,
    theme: &ColorfulTheme,
    workspace: &str,
    slug: &str,
) {
    let result = async {
        if settings.config.project_keys.contains_key(slug)
            && !Confirm::with_theme(theme)
                .with_prompt("This computer has a key for this project. Make another?")
                .default(false)
                .interact()?
        {
            return Ok(());
        }
        if !Confirm::with_theme(theme)
            .with_prompt("Make an API key for this project?")
            .default(true)
            .interact()?
        {
            return Ok(());
        }
        let name: String = Input::with_theme(theme)
            .with_prompt("Key name")
            .default(slug.chars().take(64).collect())
            .interact_text()?;
        let limit: String = Input::with_theme(theme)
            .with_prompt("Spend limit in USD (empty for none)")
            .allow_empty(true)
            .validate_with(|text: &String| -> Result<(), String> {
                match text.trim() {
                    "" => Ok(()),
                    t => t
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .map(|_| ())
                        .ok_or_else(|| "enter an amount above 0".to_string()),
                }
            })
            .interact_text()?;
        let spend_limit = limit.trim().parse::<f64>().ok();
        let period = match spend_limit {
            Some(_) => Some(
                [Period::Day, Period::Week, Period::Month][Select::with_theme(theme)
                    .with_prompt("The limit resets every")
                    .items(["day", "week", "month"])
                    .default(2)
                    .interact()?],
            ),
            None => None,
        };
        let days: String = Input::with_theme(theme)
            .with_prompt("Expires in days (empty for never)")
            .allow_empty(true)
            .validate_with(|text: &String| -> Result<(), String> {
                match text.trim() {
                    "" => Ok(()),
                    t => t
                        .parse::<u32>()
                        .ok()
                        .filter(|d| *d > 0)
                        .map(|_| ())
                        .ok_or_else(|| "enter a whole number of days".to_string()),
                }
            })
            .interact_text()?;
        let preset: String = Input::with_theme(theme)
            .with_prompt("Preset that limits what the key can buy (its address, empty for none)")
            .allow_empty(true)
            .interact_text()?;
        let issued = account
            .issue_key(
                token,
                &NewKey {
                    name: name.trim(),
                    scope: KeyScope::Spend,
                    expires_in_days: days.trim().parse().ok(),
                    spend_limit_usd: spend_limit,
                    spend_limit_period: period,
                    preset_constraint_slug: Some(preset.trim()).filter(|p| !p.is_empty()),
                },
            )
            .await
            .map_err(super::explain)?;
        settings.config.project_keys.insert(
            slug.to_string(),
            ProjectKey {
                workspace: workspace.to_string(),
                key: issued.api_key,
            },
        );
        settings.save()?;
        println!(
            "{} made the key {} ({}). It is saved on this computer for {} and not shown.",
            style("✓").green().bold(),
            style(name.trim()).bold(),
            issued.key_id,
            style(slug).bold()
        );
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = result {
        println!(
            "  {} no key was made: {e:#}\n  Run `arc project init` again to make one.",
            style("note:").yellow().bold()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_follows_the_name_as_the_app_makes_it() {
        assert_eq!(slug_of("  Inference Hub!  "), "inference-hub");
        assert_eq!(slug_of("a__b"), "a-b");
        assert_eq!(slug_of("---"), "");
        assert_eq!(slug_of(&"x".repeat(80)).len(), 63);
    }
}
