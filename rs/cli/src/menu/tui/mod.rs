//! The full-screen menu of `arc`. `app` holds the state and the keys,
//! `ui` draws, `data` loads in the background, and this file runs the loop.
//! A tool, a sign-in or a wizard owns the terminal while it runs, so the loop
//! leaves the full screen for it and comes back afterwards.

mod app;
mod data;
mod eligibility;
mod filters;
mod ui;

use crate::api::KeyScope;
use crate::commands::{self, BrowserLogin, CreateKey, Jobs};
use crate::config::{Config, Settings};
use crate::install;
use crate::launch::{self, Request};
use crate::worktree::Repo;
use anyhow::Result;
pub use app::read_mcp;
use app::{Action, App, Screen};
use console::Term;
use data::{Msg, Want};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub async fn run(settings: &mut Settings) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, settings).await;
    ratatui::restore();
    result
}

async fn event_loop(terminal: &mut DefaultTerminal, settings: &mut Settings) -> Result<()> {
    let animate = std::env::var_os("INFERENCE_NO_ANIMATION").is_none();
    let mut app = App::new(settings, animate);
    if app::signed_in(settings) {
        commands::refresh_label(settings).await;
    }
    let (tx, mut rx) = unbounded_channel::<Msg>();
    if app::signed_in(settings) {
        app.balance = data::Load::Loading;
        data::spawn(&tx, settings, Want::Balance);
    }
    loop {
        drain(&mut app, &mut rx, &tx, settings);
        app.tick();
        terminal.draw(|frame| ui::draw(frame, &app, settings))?;
        if !event::poll(Duration::from_millis(40))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        // A key must not change a screen the person cannot see.
        if !ui::fits(terminal.get_frame().area()) {
            if quits(key) {
                return Ok(());
            }
            continue;
        }
        let action = app.key(key, settings);
        if !handle(action, terminal, &mut app, settings, &tx).await? {
            return Ok(());
        }
    }
}

fn quits(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
        || (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c'))
}

fn drain(
    app: &mut App,
    rx: &mut UnboundedReceiver<Msg>,
    tx: &UnboundedSender<Msg>,
    settings: &Settings,
) {
    while let Ok(msg) = rx.try_recv() {
        match app.apply(msg) {
            Action::Load(wants) => load(tx, settings, &wants),
            Action::CountFilter(query) => data::count_filter(tx, settings, query),
            _ => {}
        }
    }
}

fn load(tx: &UnboundedSender<Msg>, settings: &Settings, wants: &[Want]) {
    for want in wants {
        data::spawn(tx, settings, *want);
    }
}

/// Runs an action. Returns `false` when the person quits.
async fn handle(
    action: Action,
    terminal: &mut DefaultTerminal,
    app: &mut App,
    settings: &mut Settings,
    tx: &UnboundedSender<Msg>,
) -> Result<bool> {
    match action {
        Action::None => {}
        Action::Quit => return Ok(false),
        Action::Load(wants) => load(tx, settings, &wants),
        Action::Revoke(id) => data::revoke(tx, settings, id),
        Action::Launch(id) => {
            start_tool(
                terminal,
                app,
                settings,
                Request::new(launch::find_tool(id)?),
            )
            .await?;
            if app::signed_in(settings) {
                load(tx, settings, &[Want::Balance]);
            }
        }
        Action::Install(id) => {
            let tool = launch::find_tool(id)?;
            ratatui::restore();
            let outcome = install::run(tool).await;
            come_back(terminal, outcome)?;
            app.refresh_sessions(settings);
        }
        Action::LaunchIn { tool, worktree } => {
            let request = Request {
                worktree: Some(Some(worktree)),
                ..Request::new(launch::find_tool(tool)?)
            };
            start_tool(terminal, app, settings, request).await?;
            app.reload_worktrees();
        }
        Action::WorktreeRemove(name) => {
            let outcome = Repo::current().and_then(|repo| repo.remove_named(&name, false));
            match outcome {
                Ok((_, true)) => app.say(format!("Removed {name}.")),
                Ok((_, false)) => {
                    app.say(format!("Removed {name}. Its branch has commits and stays."))
                }
                Err(e) => app.say(format!("Could not remove {name}: {e:#}")),
            }
            app.reload_worktrees();
        }
        Action::WorktreePrune => {
            match Repo::current().and_then(|repo| repo.prune(false)) {
                Ok(removed) => app.say(format!("Removed {} worktree(s).", removed.len())),
                Err(e) => app.say(format!("Could not prune: {e:#}")),
            }
            app.reload_worktrees();
        }
        Action::InitProject => match init_project(settings) {
            Ok(path) => {
                app.refresh_trust(settings);
                app.say(format!(
                    "Saved to {}. Changes now go there.",
                    path.display()
                ));
            }
            Err(e) => app.say(format!("Could not save: {e:#}")),
        },
        Action::Resume => {
            let request = launch::resume_request(settings)?;
            ratatui::restore();
            let outcome = launch::run(settings, request).await;
            come_back(terminal, outcome.map(|_| ()))?;
            reload_config(settings);
            app.refresh_sessions(settings);
            if app::signed_in(settings) {
                load(tx, settings, &[Want::Balance]);
            }
        }
        Action::Switch(workspace) => {
            let outcome = settings
                .config
                .switch_to(&workspace)
                .and_then(|()| settings.save());
            match outcome {
                Ok(()) => {
                    app.forget_account();
                    app.say(format!(
                        "Now in {}.",
                        settings.config.workspace_display(&workspace)
                    ));
                    reload_account(app, settings, tx);
                }
                Err(e) => app.say(format!("Could not switch: {e:#}")),
            }
        }
        Action::SignIn { keys } => {
            ratatui::restore();
            let outcome = commands::login_browser(
                settings,
                BrowserLogin {
                    write: false,
                    keys,
                    projects: false,
                    open_browser: true,
                    base_url: None,
                    account_url: None,
                    // None here lets `login_browser` ask the person for a
                    // label and name the key `arc [label] <stamp>`.
                    key_name: None,
                },
            )
            .await;
            let ok = outcome.is_ok();
            come_back(terminal, outcome)?;
            app.forget_account();
            if ok {
                app.say("Signed in. Back where you were.");
                reload_account(app, settings, tx);
            }
        }
        Action::SaveKey => {
            ratatui::restore();
            let outcome = commands::login_key(settings, None, None);
            come_back(terminal, outcome)?;
        }
        Action::CountFilter(query) => data::count_filter(tx, settings, query),
        Action::NewKey => {
            ratatui::restore();
            let outcome = commands::keys_create(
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
            .await;
            come_back(terminal, outcome)?;
            app.keys = data::Load::Idle;
            if app.screen == Screen::Keys {
                app.keys = data::Load::Loading;
                load(tx, settings, &[Want::Keys]);
            }
        }
        Action::McpSetup { client, stdio } => {
            ratatui::restore();
            let outcome = commands::mcp::setup(settings, client, stdio, false).await;
            come_back(terminal, outcome)?;
            app.mcp = app::read_mcp();
        }
        Action::McpRemove(client) => {
            ratatui::restore();
            let outcome = commands::mcp::remove(client, false);
            come_back(terminal, outcome)?;
            app.mcp = app::read_mcp();
        }
        Action::ShowJob(id) => {
            ratatui::restore();
            let outcome = commands::jobs(
                settings,
                Jobs {
                    job_id: Some(id),
                    days: commands::DEFAULT_JOB_DAYS,
                    limit: 25,
                    json: false,
                },
            )
            .await;
            come_back(terminal, outcome)?;
        }
    }
    Ok(true)
}

/// Reads again what depends on the workspace: the screen's data and the
/// balance in the header.
fn reload_account(app: &mut App, settings: &Settings, tx: &UnboundedSender<Msg>) {
    let screen = app.screen;
    let mut wants = match app.go(screen, settings) {
        Action::Load(wants) => wants,
        _ => vec![],
    };
    if app::signed_in(settings) && !wants.contains(&Want::Balance) {
        app.balance = data::Load::Loading;
        wants.push(Want::Balance);
    }
    load(tx, settings, &wants);
}

/// Shows what went wrong, waits for a key so the output stays readable, then
/// takes the full screen back.
fn come_back(terminal: &mut DefaultTerminal, outcome: Result<()>) -> Result<()> {
    if let Err(e) = &outcome {
        eprintln!("{} {e:#}", console::style("error:").red().bold());
    }
    println!("{}", console::style("press any key to return to arc").dim());
    let _ = Term::stdout().read_key();
    *terminal = ratatui::init();
    Ok(())
}

/// A tool or a wizard saved settings in the file. Reads the ones the
/// full screen shows.
fn reload_config(settings: &mut Settings) {
    if let Ok(config) = Config::load(&settings.path) {
        settings.config.last_session = config.last_session;
    }
}

/// Saves the settings that apply now to the project file of this folder, then
/// lays the file over them, so later changes go to the file.
fn init_project(settings: &mut Settings) -> Result<std::path::PathBuf> {
    if settings.switched {
        anyhow::bail!("this run acts in another workspace for one command");
    }
    let path = crate::commands::write_project(settings)?;
    settings.use_project(path.clone())?;
    Ok(path)
}

/// Runs a tool on the full screen's behalf: leaves the full screen, runs it,
/// and comes back with the settings and sessions it changed.
async fn start_tool(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    settings: &mut Settings,
    request: Request,
) -> Result<()> {
    ratatui::restore();
    let outcome = launch::run(settings, request).await;
    come_back(terminal, outcome.map(|_| ()))?;
    reload_config(settings);
    app.refresh_sessions(settings);
    Ok(())
}
