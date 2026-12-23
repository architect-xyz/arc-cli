//! `arc`: start coding agents against the Architect Inference exchange, manage
//! API keys, and sign in with the browser.

mod announcement;
mod api;
mod browser;
mod claude_home;
mod cli;
mod commands;
mod config;
mod harness;
mod install;
mod key_check;
mod launch;
mod legacy_env;
mod menu;
mod models;
mod options;
mod record;
mod rules;
mod session;
mod telemetry;
#[cfg(test)]
mod test_support;
mod trust;
mod ui;
mod update;
mod worktree;

use anyhow::Result;
use clap::Parser;
use cli::{
    Cli, CollectionsCommand, Command, DesktopCommand, ExternalArgs, HarnessArgs, KeysCommand,
    McpCommand, ModelCommand, OrderCommand, PresetsCommand, ProjectCommand, RecordCommand,
    TelemetryAction, WorkspaceCommand, WorktreeCommand,
};
use commands::{BrowserLogin, CreateKey};
use config::Settings;
use console::style;
use harness::Tool;
use launch::Request;
use models::picker;
use std::io::IsTerminal;

#[tokio::main]
async fn main() {
    legacy_env::adopt();
    warn_if_called_by_the_old_name();
    let code = match run(Cli::parse_with_help()).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{} {e:#}", style("error:").red().bold());
            1
        }
    };
    std::process::exit(code);
}

/// The installer links `liquid` to `arc` so that scripts keep working. Only a
/// terminal sees the note, so it never reaches a script's output.
fn warn_if_called_by_the_old_name() {
    let called = std::env::args_os().next().and_then(|a| {
        std::path::Path::new(&a)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    });
    if called.as_deref() == Some("liquid") && std::io::stderr().is_terminal() {
        eprintln!("note: `liquid` is now `arc`. The old name stops working in a later release.");
    }
}

/// Which settings file a run uses. A flag wins over `INFERENCE_SCOPE`, and
/// `--local` over `--global`.
fn scope_choice(local: bool, global: bool, env: &str) -> config::Choice {
    match (local, global, env) {
        (true, ..) | (false, false, "local") => config::Choice::Local,
        (_, true, _) | (false, false, "global") => config::Choice::Global,
        _ => config::Choice::Auto,
    }
}

async fn run(cli: Cli) -> Result<i32> {
    let dir = std::env::current_dir()
        .map_err(|e| anyhow::anyhow!("cannot read the current folder: {e}"))?;
    let scope = std::env::var("INFERENCE_SCOPE").unwrap_or_default();
    let choice = scope_choice(cli.local, cli.global, &scope);
    let mut settings = Settings::load(choice, &dir)?;
    let project_applies = !matches!(cli.command, Some(Command::Trust { .. }));
    settings.select_workspace(cli.workspace.as_deref(), project_applies, trust::require)?;
    let (name, tool) = cli
        .command
        .as_ref()
        .map_or(("menu", None), Command::telemetry);
    // The bridge is a pipe that an agent owns. A report to the network after
    // its input ends would keep the agent waiting for it to exit.
    if name == "mcp.serve" {
        return dispatch(cli, &mut settings).await;
    }
    let usage = telemetry::Run::begin(&settings, name, tool);
    let notice = update::Notice::begin(&settings.config, name);
    let result = dispatch(cli, &mut settings).await;
    // Both waits are network round trips at exit, so they run together.
    let path = settings.path.clone();
    let finish_notice = async {
        if let Some(notice) = notice {
            notice.finish(&path).await;
        }
    };
    tokio::join!(usage.finish(&mut settings, &result), finish_notice);
    result
}

async fn dispatch(cli: Cli, settings: &mut Settings) -> Result<i32> {
    let flag = match (cli.tui, cli.classic) {
        (true, _) => Some(menu::Ui::Tui),
        (_, true) => Some(menu::Ui::Classic),
        _ => None,
    };
    let Some(command) = cli.command else {
        if flag.is_none()
            && let Some(id) = settings.config.tool.clone()
        {
            let tool = launch::find_tool(&id)?;
            return launch::run(settings, Request::new(tool)).await;
        }
        menu::run(settings, flag).await?;
        return Ok(0);
    };
    match command {
        Command::Login {
            key: Some(key),
            base_url,
            ..
        } => commands::login_key(settings, key, base_url)?,
        Command::Login {
            key: None,
            base_url,
            browser: _,
            write,
            keys,
            projects,
            no_open,
            account_url,
        } => {
            // `None` lets `login_browser` prompt the person for a label and
            // format the key name `arc [label] <stamp>`, so a workspace can
            // tell whose sign-in made each key.
            let login = BrowserLogin {
                write,
                keys,
                projects,
                open_browser: !no_open,
                base_url,
                account_url,
                key_name: None,
            };
            commands::login_browser(settings, login).await?
        }
        Command::Logout { workspace } => commands::logout(settings, workspace.as_deref())?,
        Command::Whoami { json } => commands::whoami(settings, json).await?,
        Command::Record {
            command,
            slug,
            prompts,
        } => match command {
            Some(RecordCommand::Status { slug, json }) => {
                commands::record::status(settings, slug.as_deref(), json)?
            }
            Some(RecordCommand::Review { slug, list }) => {
                commands::record::review(settings, slug.as_deref(), list)?
            }
            Some(RecordCommand::Publish { slug, clear }) => {
                commands::record::publish(settings, slug.as_deref(), clear).await?
            }
            Some(RecordCommand::Off { slug }) => commands::record::off(settings, slug.as_deref())?,
            Some(RecordCommand::Forget { slug, yes }) => {
                commands::record::forget(settings, slug.as_deref(), yes)?
            }
            None if prompts => commands::record::enable(settings, slug.as_deref())?,
            None => commands::record::status(settings, slug.as_deref(), false)?,
        },
        Command::Project { command } => match command {
            ProjectCommand::Init {
                name,
                existing,
                no_open,
            } => {
                commands::project::init(
                    settings,
                    commands::project::Init {
                        name,
                        existing,
                        no_open,
                    },
                )
                .await?
            }
            ProjectCommand::Link { slug, tag } => commands::project::link(&slug, tag.as_deref())?,
            ProjectCommand::Unlink => commands::project::unlink()?,
            ProjectCommand::Show { json } => commands::project::show(settings, json)?,
        },
        Command::Keys { command } => match command {
            KeysCommand::List { all, json } => commands::keys_list(settings, all, json).await?,
            KeysCommand::Create {
                name,
                scope,
                expires_days,
                spend_limit,
                period,
                save,
                json,
            } => {
                let create = CreateKey {
                    name,
                    scope,
                    expires_days,
                    spend_limit,
                    period,
                    save,
                    json,
                };
                commands::keys_create(settings, create).await?
            }
            KeysCommand::Revoke { key_id } => commands::keys_revoke(settings, &key_id).await?,
        },
        Command::Workspace { command } => match command {
            WorkspaceCommand::List { json } => commands::workspace_list(settings, json)?,
            WorkspaceCommand::Use { workspace } => {
                commands::workspace_use(settings, workspace.as_deref())?
            }
            WorkspaceCommand::Balance { json } => {
                commands::workspace_balance(settings, json).await?
            }
            WorkspaceCommand::Usage { days, json } => {
                commands::workspace_usage(settings, days, json).await?
            }
        },
        Command::Job {
            job_id,
            days,
            limit,
            json,
        } => {
            let request = commands::Jobs {
                job_id,
                days,
                limit,
                json,
            };
            commands::jobs(settings, request).await?
        }
        Command::Order(args) => match args.command {
            Some(OrderCommand::Place {
                prompt,
                model,
                cap,
                max_tokens,
                expires,
                idempotency_key,
                json,
            }) => {
                let order = commands::PlaceOrder {
                    prompt,
                    model,
                    cap_usd: cap,
                    max_tokens,
                    expires_in_seconds: expires,
                    idempotency_key,
                    json,
                };
                commands::order_place(settings, order).await?
            }
            Some(OrderCommand::Cancel { order_id, json }) => {
                commands::order_cancel(settings, &order_id, json).await?
            }
            None => {
                let request = commands::Orders {
                    order_id: args.order_id,
                    status: args.status,
                    limit: args.limit,
                    json: args.json,
                };
                commands::orders(settings, request).await?
            }
        },
        Command::Model(args) => match args.command {
            Some(ModelCommand::Open { search, no_open }) => {
                commands::model_open(settings, search, !no_open)?
            }
            Some(ModelCommand::Alias { name, model }) => {
                commands::model_alias(settings, name, model)?
            }
            Some(ModelCommand::Apply { parts }) => commands::model_apply(settings, &parts).await?,
            None if args.subagent.is_some() || args.auto_mode.is_some() => {
                commands::models(settings, args.name, args.subagent, args.auto_mode)?
            }
            None => {
                picker::run(
                    settings,
                    picker::Query {
                        name: args.name,
                        filter: args.filter,
                        json: args.json,
                        list: args.list,
                        ..picker::Query::default()
                    },
                )
                .await?
            }
        },
        Command::Collections(args) => {
            let request = match args.command {
                Some(CollectionsCommand::Show { name, json }) => commands::Collections {
                    show: Some(name),
                    group: None,
                    search: None,
                    json,
                },
                None => commands::Collections {
                    show: None,
                    group: args.group,
                    search: args.search,
                    json: args.json,
                },
            };
            commands::collections(settings, request).await?
        }
        Command::Presets(args) => {
            let request = match args.command {
                Some(PresetsCommand::Show { name, json }) => commands::Presets {
                    show: Some(name),
                    json,
                },
                None => commands::Presets {
                    show: None,
                    json: args.json,
                },
            };
            commands::presets(settings, request).await?
        }
        Command::Config {
            key,
            value,
            sources,
        } => options::run(settings, key, value, sources).await?,
        Command::Cap { value } => commands::cap(settings, value)?,
        Command::Zdr { value } => commands::zdr(settings, value)?,
        Command::Init {
            force,
            print,
            check,
        } => commands::init(settings, force, print, check)?,
        Command::Setup => commands::setup(settings).await?,
        Command::Doctor { json } => commands::doctor(settings, json)?,
        Command::Trust { revoke } => trust::run(settings, revoke)?,
        Command::Worktree { json, command } => match command {
            None => commands::worktree_list(json)?,
            Some(WorktreeCommand::List { json }) => commands::worktree_list(json)?,
            Some(WorktreeCommand::Rm { name, force }) => commands::worktree_rm(&name, force)?,
            Some(WorktreeCommand::Prune { dry_run }) => commands::worktree_prune(dry_run)?,
        },
        Command::Claude(args) => {
            return start(settings, launch::find_tool("claude-code")?, args).await;
        }
        Command::Codex(args) => return start(settings, launch::find_tool("codex")?, args).await,
        Command::Opencode(args) => {
            return start(settings, launch::find_tool("opencode")?, args).await;
        }
        Command::Run { tool, args } => {
            return start(settings, launch::find_tool(&tool)?, args).await;
        }
        Command::Mcp { command } => match command {
            None => commands::mcp::status(),
            Some(McpCommand::Remove { client, print }) => commands::mcp::remove(client, print)?,
            Some(McpCommand::Serve) => commands::mcp::serve(settings).await?,
            Some(McpCommand::Url) => commands::mcp::url(settings),
            Some(command) => {
                if let Some((client, setup)) = command.setup() {
                    commands::mcp::setup(settings, client, setup.stdio, setup.print).await?;
                }
            }
        },
        Command::Desktop { command } => match command {
            None => commands::desktop::status(settings)?,
            Some(DesktopCommand::Key) => commands::desktop::key(settings)?,
            Some(DesktopCommand::Remove { app, print }) => {
                commands::desktop::remove(settings, app, print)?
            }
            Some(command) => {
                if let Some((app, setup)) = command.setup() {
                    commands::desktop::setup(
                        settings,
                        app,
                        setup.model.as_deref(),
                        setup.cap,
                        setup.print,
                    )
                    .await?;
                }
            }
        },
        Command::Tools { json } => commands::tools(json)?,
        Command::Connect {
            tool,
            model,
            cap,
            filter,
        } => commands::connect(
            settings,
            tool,
            model,
            cap,
            (!filter.is_empty()).then_some(filter),
        )?,
        Command::Api {
            method,
            path,
            data,
            form,
            header,
            cap,
        } => {
            return commands::api::api(
                settings,
                commands::api::ApiRequest {
                    method,
                    path,
                    data,
                    form,
                    headers: header,
                    cap_usd: cap,
                },
            )
            .await;
        }
        Command::Exec {
            model,
            cap,
            command,
        } => {
            return launch::exec(settings, model, cap, command).await;
        }
        Command::Telemetry { action } => match action {
            Some(TelemetryAction::On) => telemetry::set(settings, true)?,
            Some(TelemetryAction::Off) => telemetry::set(settings, false)?,
            Some(TelemetryAction::Status) | None => telemetry::status(settings),
        },
        Command::Update => update::run().await?,
        Command::External(words) => {
            let (name, rest) = words.split_first().expect("clap gives at least the name");
            let tool = launch::find_tool(name)
                .map_err(|e| anyhow::anyhow!("{e}\nSee `arc --help` for commands."))?;
            let args = ExternalArgs::try_parse_from(
                std::iter::once(format!("arc {name}")).chain(rest.iter().cloned()),
            );
            return match args {
                Ok(parsed) => start(settings, tool, parsed.args).await,
                Err(e) => e.exit(),
            };
        }
    }
    Ok(0)
}

async fn start(settings: &Settings, tool: &'static Tool, args: HarnessArgs) -> Result<i32> {
    launch::run(settings, args.request(tool)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::Choice;

    #[test]
    fn a_flag_beats_the_environment_and_local_beats_global() {
        assert_eq!(scope_choice(false, false, ""), Choice::Auto);
        assert_eq!(scope_choice(false, false, "local"), Choice::Local);
        assert_eq!(scope_choice(false, false, "global"), Choice::Global);
        assert_eq!(scope_choice(false, true, "local"), Choice::Global);
        assert_eq!(scope_choice(true, false, "global"), Choice::Local);
        assert_eq!(scope_choice(true, true, ""), Choice::Local);
        assert_eq!(scope_choice(false, false, "nonsense"), Choice::Auto);
    }
}
