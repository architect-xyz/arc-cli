//! Starts a tool with the exchange in its settings.

use crate::api::{ApiError, Exchange};
use crate::claude_home;
use crate::commands::mcp::Client;
use crate::config::project::ProjectLink;
use crate::config::{LastSession, Settings};
use crate::harness::agents::claude::{self, Spec, order::Start};
use crate::harness::{self, Kind, Launch, Plan, Tool};
use crate::key_check;
use crate::models;
use crate::record;
use crate::record::proxy::{Recorder, Summary};
use crate::record::store::Store;
use crate::session;
use crate::session::key::SessionKey;
use crate::trust;
use crate::ui::usd;
use crate::worktree::{self, Repo};
use anyhow::{Context, Result, anyhow, bail};
use console::style;
use reqwest::StatusCode;
use std::io::{ErrorKind, IsTerminal};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

pub struct Request {
    pub tool: &'static Tool,
    /// The name as the person typed it. `None` uses the saved model.
    pub model: Option<String>,
    pub cap_usd: Option<f64>,
    /// Filters on the model list, as the parts a person typed. `None` uses
    /// the saved filter.
    pub filter: Option<Vec<String>>,
    /// `Some` runs the tool in a new git worktree. The inner value is the
    /// name the person gave.
    pub worktree: Option<Option<String>>,
    /// The address of a project of the exchange for this run only. The
    /// default is the link of the folder. See [`crate::record::link`].
    pub project: Option<String>,
    /// Do not record prompts in this run, though recording is on.
    pub no_record: bool,
    /// Run in the current folder though the settings turn worktrees on.
    pub no_worktree: bool,
    /// The branch or commit a new worktree starts from.
    pub base: Option<String>,
    /// `Some(true)` keeps the worktree of a run that changed nothing.
    pub keep: Option<bool>,
    pub args: Vec<String>,
}

impl Request {
    /// A run with the saved model, cap and filter, in the current folder.
    pub fn new(tool: &'static Tool) -> Self {
        Self {
            tool,
            model: None,
            cap_usd: None,
            filter: None,
            worktree: None,
            project: None,
            no_record: false,
            no_worktree: false,
            base: None,
            keep: None,
            args: vec![],
        }
    }

    /// A request for the session that ended last: the same tool, model and
    /// cap, and the tool's own option to open its latest conversation. A
    /// session that had a separate subagent model keeps the saved models,
    /// because its label holds two names.
    pub fn resume(tool: &'static Tool, last: &LastSession) -> Self {
        let single = !last.model.contains(", subagents");
        Self {
            model: (single && tool.id != "claude-code").then(|| last.model.clone()),
            cap_usd: last.cap_usd,
            args: tool
                .caps
                .resume
                .unwrap_or_default()
                .iter()
                .map(|arg| arg.to_string())
                .collect(),
            ..Self::new(tool)
        }
    }
}

/// The tools that run subagents on a model of their own.
const SUBAGENT_TOOLS: [&str; 2] = ["claude-code", "opencode"];

/// The models for one run. Only Claude Code and OpenCode have a separate
/// subagent model, and only Claude Code has an auto mode model.
#[derive(Debug, PartialEq)]
pub struct Models {
    pub main: String,
    pub subagent: Option<String>,
    pub auto_mode: Option<String>,
}

impl From<&Models> for claude_home::Slots {
    fn from(models: &Models) -> Self {
        Self {
            main: models.main.clone(),
            subagent: models
                .subagent
                .clone()
                .unwrap_or_else(|| models.main.clone()),
        }
    }
}

impl Models {
    /// A `main/sub` spec comes first. Next, `--model`, which can be an alias,
    /// is used for everything. Next come the saved models: the primary model
    /// runs the main agent, as after a `/model` choice, which saves the same
    /// setting, and the saved subagent model runs the rest. A spec with no
    /// `/sub` also takes the saved subagent model. With nothing saved, Claude
    /// Code uses Opus and Auto, and OpenCode uses one model for everything.
    /// The auto mode model is the saved one in every case.
    pub fn resolve(
        settings: &Settings,
        tool: &Tool,
        typed: Option<&str>,
        spec: Option<Spec>,
    ) -> Result<Self> {
        if spec.is_some() && typed.is_some() {
            bail!("use `--model` or `main/sub`, not both");
        }
        let saved_subagent = settings
            .config
            .subagent_model
            .clone()
            .filter(|_| SUBAGENT_TOOLS.contains(&tool.id));
        let auto_mode = settings
            .config
            .auto_mode_model
            .as_deref()
            .filter(|_| tool.id == "claude-code")
            .map(|name| settings.model_for_run(Some(name)));
        let spec = match spec {
            Some(spec) if spec.subagent_named => spec,
            Some(spec) => Spec {
                subagent: saved_subagent.unwrap_or(spec.subagent),
                ..spec
            },
            None if tool.id == "claude-code" && typed.is_none() => {
                let roles = Spec::default_roles();
                Spec {
                    main: settings.config.model.clone().unwrap_or(roles.main),
                    subagent: saved_subagent.unwrap_or(roles.subagent),
                    ..roles
                }
            }
            None => {
                let typed = typed.map(|name| {
                    claude::alias_with(name, &settings.config.model_aliases)
                        .unwrap_or(name.to_string())
                });
                return Ok(Self {
                    main: settings.model_for_run(typed.as_deref()),
                    subagent: saved_subagent
                        .filter(|_| typed.is_none())
                        .map(|name| settings.model_for_run(Some(&name))),
                    auto_mode,
                });
            }
        };
        Ok(Self {
            main: settings.model_for_run(Some(&spec.main)),
            subagent: Some(settings.model_for_run(Some(&spec.subagent))),
            auto_mode,
        })
    }

    pub fn label(&self) -> String {
        match &self.subagent {
            Some(subagent) if *subagent != self.main => {
                format!("{}, subagents {subagent}", self.main)
            }
            _ => self.main.clone(),
        }
    }
}

/// The request that resumes the session that ended last, for the menus.
pub fn resume_request(settings: &Settings) -> Result<Request> {
    let last = settings
        .config
        .last_session
        .as_ref()
        .context("no session to resume")?;
    Ok(Request::resume(find_tool(&last.tool)?, last))
}

/// Looks a tool up by id or alias.
pub fn find_tool(name: &str) -> Result<&'static Tool> {
    harness::find(name).ok_or_else(|| {
        let ids: Vec<_> = harness::all().iter().map(|t| t.id).collect();
        anyhow!("unknown tool `{name}`; choose one of: {}", ids.join(", "))
    })
}

fn launch<'a>(
    settings: &'a Settings,
    base_url: &'a str,
    key: &'a str,
    model: &'a str,
    cap_usd: Option<f64>,
    filter: Option<&'a str>,
) -> Launch<'a> {
    Launch {
        base_url,
        api_key: key,
        model,
        subagent_model: None,
        auto_mode_model: None,
        cap_usd: cap_usd.or(settings.config.cap_usd),
        filter,
        ttft_ms: settings.config.ttft_ms,
        rules: settings.config.rules.as_deref(),
        tag: None,
        context_tokens: settings.config.context_tokens,
        output_tokens: None,
        effort: settings.config.effort.as_deref(),
        catalog: &[],
        long_context: &[],
        claude_home: None,
        claude_start: Default::default(),
        add_mcp: false,
    }
}

/// Whether the agent gets the MCP server of the exchange with the key of the
/// launch, so that it can buy images, speech and video. A server that
/// `arc mcp` added stays in place, because the person chose its key at the
/// consent page.
fn adds_mcp(tool: &Tool, home: &Path, claude_home: Option<&claude_home::ClaudeHome>) -> bool {
    match (tool.id, claude_home) {
        ("claude-code", Some(claude_home)) => !claude_home::holds_server(&claude_home.dir),
        ("opencode", None) => !Client::Opencode.is_added(home),
        _ => false,
    }
}

/// The window and the output limit to tell the tool. Without a window, Claude Code assumes 200k tokens
/// for a name it does not know, and other tools assume 128k, so they compact
/// the session too early. A saved value wins. Otherwise the exchange states
/// the window of the model. If the exchange could not be reached (`cards` is
/// `None`), no window is set and the tool uses its own default.
///
/// The second value is the output limit that the exchange states for the
/// model. It does not depend on a saved window.
fn limits_for(
    settings: &Settings,
    cards: Option<&[models::Card]>,
    model: &str,
) -> (Option<u64>, Option<u64>) {
    let card = cards.and_then(|cards| models::find(cards, model));
    let window = settings
        .config
        .context_tokens
        .or_else(|| card.and_then(models::Card::window));
    (window, card.and_then(models::Card::output_limit))
}

/// Refuses a run whose model the exchange does not provide.
///
/// A name on the model list needs no request. The list leaves out collections,
/// BYOK aliases and bare presets, so the exchange judges each other name. Only
/// `model_not_found` refuses a name. With no list, or another failure, the
/// tool starts.
async fn refuse_unknown_models(
    settings: &Settings,
    cards: Option<&[models::Card]>,
    names: &[&str],
) -> Result<()> {
    let Some(cards) = cards else {
        return Ok(());
    };
    let mut unlisted: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| models::find(cards, name).is_none())
        .collect();
    unlisted.sort_unstable();
    unlisted.dedup();
    if unlisted.is_empty() {
        return Ok(());
    }
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    for name in unlisted {
        if let Err(e) = exchange.dry_run(key, name).await
            && let Some(refusal) = model_not_found(&e)
        {
            bail!("{} Run `arc model` to see the models.", refusal.message);
        }
    }
    Ok(())
}

fn model_not_found(e: &anyhow::Error) -> Option<&ApiError> {
    e.downcast_ref::<ApiError>()
        .filter(|e| e.status == StatusCode::NOT_FOUND && e.code == "model_not_found")
}

/// The names of `names` that hold a million tokens or more, which Claude Code
/// lists with `[1m]`. If the exchange could not be reached, none: the name goes
/// as it is, and the router accepts it with or without the suffix.
fn long_names(cards: Option<&[models::Card]>, names: &[&str]) -> Vec<String> {
    let Some(cards) = cards else {
        return vec![];
    };
    names
        .iter()
        .filter(|name| {
            models::find(cards, name)
                .and_then(models::Card::window)
                .is_some_and(|window| window >= 1_000_000)
        })
        .map(|name| name.to_string())
        .collect()
}

/// How a request chooses a worktree: `None` runs in the current folder,
/// `Some(name)` makes one, with the name the person gave. A flag wins over the
/// `enabled` setting.
fn worktree_choice(
    request: &Request,
    settings: &crate::config::project::WorktreeSettings,
) -> Result<Option<Option<String>>> {
    let choice = match (&request.worktree, request.no_worktree) {
        (_, true) => None,
        (Some(name), false) => Some(name.clone()),
        (None, false) => settings.enabled.unwrap_or(false).then_some(None),
    };
    if choice.is_none() && (request.base.is_some() || request.keep.is_some()) {
        bail!(
            "`--base`, `--keep` and `--no-keep` need `--worktree`, or `enabled = true` under [worktree] in the settings"
        );
    }
    Ok(choice)
}

/// The tool's arguments with the model spec taken off the front, and the
/// resume arguments put back at the front. Claude Code reads `main/sub` as a
/// first argument. OpenCode does too, unless the argument is a folder.
fn split_model_arg(
    tool: &Tool,
    mut args: Vec<String>,
    aliases: &std::collections::BTreeMap<String, String>,
) -> Result<(Vec<String>, Option<Spec>)> {
    let resume_len = tool
        .caps
        .resume
        .filter(|resume| {
            args.starts_with(&resume.iter().map(|a| a.to_string()).collect::<Vec<_>>())
        })
        .map_or(0, <[_]>::len);
    let resumed: Vec<String> = args.drain(..resume_len).collect();
    let spec = match args.first() {
        Some(first) if tool.id == "claude-code" => Spec::parse_with(first, aliases)?,
        Some(first) if tool.id == "opencode" && !Path::new(first).exists() => {
            Spec::parse_uniform_with(first, aliases)?
        }
        _ => None,
    };
    if spec.is_some() {
        args.remove(0);
    }
    args.splice(0..0, resumed);
    Ok((args, spec))
}

/// The models of a start of Claude Code, and how Claude Code gets the main one.
/// No spec means `--model` or the saved models.
fn claude_model(args: &[String], spec: Option<Spec>, typed: bool) -> Result<(Option<Spec>, Start)> {
    let (spec, start) = if spec.is_some() || typed {
        (spec, Start::Flag)
    } else {
        let dir = std::env::current_dir().context("cannot read the current folder")?;
        let (main, start) = claude::order::find(args, &dir, &claude_home::Dirs::from_env()?.arc);
        let spec = main.map(|main| Spec {
            main,
            subagent_named: false,
            ..Spec::default_roles()
        });
        (spec, start)
    };
    let start = match start {
        Start::Flag if claude::order::names_model(args) => Start::Environment,
        start => start,
    };
    Ok((spec, start))
}

/// Runs the tool to its end and returns its exit code. The exchange judges the
/// model name: a name it does not know is refused before the tool starts, never
/// replaced.
pub async fn run(settings: &Settings, request: Request) -> Result<i32> {
    let tool = request.tool;
    match tool.kind {
        Kind::App => bail!(
            "{} is an app with its own settings screen. Run `arc connect {}` for the values to paste.",
            tool.name,
            tool.id
        ),
        Kind::Library => bail!(
            "{} is a library. Run your program with `arc exec -- <command>`, or `arc connect {}` for the code.",
            tool.name,
            tool.id
        ),
        Kind::Launch | Kind::LaunchAfterSetup => {}
    }
    let settings_worktree = settings.config.worktree.clone().unwrap_or_default();
    let worktree_name = worktree_choice(&request, &settings_worktree)?;
    let repo = match &worktree_name {
        Some(_) => {
            let dir = std::env::current_dir().context("cannot read the current folder")?;
            Some(Repo::find(&dir)?)
        }
        None => None,
    };
    let (args, spec) = split_model_arg(tool, request.args, &settings.config.model_aliases)?;
    if worktree_name.is_none()
        && args
            .iter()
            .any(|arg| arg == "--worktree" || arg.starts_with("--worktree="))
    {
        eprintln!(
            "{} `--worktree` here goes to {}. Put it before the model to use a `arc` worktree.",
            style("note:").yellow().bold(),
            tool.name
        );
    }
    let (spec, claude_start) = match tool.id {
        "claude-code" => claude_model(&args, spec, request.model.is_some())?,
        _ => (spec, Start::default()),
    };
    let models = Models::resolve(settings, tool, request.model.as_deref(), spec)?;
    let names: Vec<&str> = std::iter::once(models.main.as_str())
        .chain(models.subagent.as_deref())
        .chain(models.auto_mode.as_deref())
        .collect();
    let cards = models::fetch_for_launch(settings, &names, Duration::from_secs(3))
        .await
        .ok();
    refuse_unknown_models(settings, cards.as_deref(), &names).await?;
    let long = match tool.id {
        "claude-code" => long_names(cards.as_deref(), &names),
        _ => vec![],
    };
    let home = PathBuf::from(std::env::var("HOME").context("HOME is not set")?);
    let claude_home = match tool.id {
        "claude-code" => Some(claude_home::prepare(
            settings,
            &claude::listed(&models.main, &long),
            (&models).into(),
        )?),
        _ => None,
    };
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    refuse_own_keys(tool, claude_home.as_ref(), &home, &dir).await?;
    let key = key_check::checked_key(settings).await?;
    // The agent gets a key for this run alone, when the exchange makes one.
    let session = session::key::mint(settings, key, tool.id).await;
    let key = session.as_ref().map_or(key, SessionKey::api_key);
    // Each `?` in this block returns here, so the key ends on an early error too.
    let ran: Result<_> = async {
        let model = models.main.clone();
        let filter = settings.model_filter(request.filter.as_deref())?;
        let project = record::link::resolve(settings, request.project.as_deref())?;
        let recorder = start_recording(settings, tool, project.as_ref(), request.no_record).await;
        let base_url = recorder
            .as_ref()
            .map_or_else(|| settings.base_url.clone(), Recorder::url);
        let mut launch = launch(
            settings,
            &base_url,
            key,
            &model,
            request.cap_usd,
            filter.as_deref(),
        );
        launch.tag = project.as_ref().map(|link| link.tag.as_str());
        launch.subagent_model = models.subagent.as_deref();
        launch.auto_mode_model = models.auto_mode.as_deref();
        launch.long_context = &long;
        let (window, output) = limits_for(settings, cards.as_deref(), &model);
        launch.context_tokens = window;
        launch.output_tokens = output;
        let catalog = if !tool.caps.catalog {
            vec![]
        } else if launch.filter.is_none()
            && let Some(cards) = &cards
        {
            cards.clone()
        } else {
            models::fetch_with_routers(settings, launch.filter, Duration::from_secs(3))
                .await
                .unwrap_or_else(|e| {
                    eprintln!(
                        "{} cannot read the model list, so {} lists {} only: {e:#}",
                        style("note:").yellow().bold(),
                        tool.name,
                        model
                    );
                    vec![]
                })
        };
        launch.catalog = &catalog;
        launch.claude_home = claude_home.as_ref();
        launch.claude_start = claude_start;
        launch.add_mcp = adds_mcp(tool, &home, claude_home.as_ref());
        let mut plan = tool.plan(&launch).context("this tool has no plan")?;
        if tool.id == "opencode" {
            harness::agents::opencode::fit_version(&mut plan, &launch, &args).await;
        }
        // Every agent learns where its key works, whatever the tool reads.
        if plan.env.get(harness::BASE_URL_VAR).is_none() {
            plan.env.set(harness::BASE_URL_VAR, base_url.clone());
        }
        write_files(&plan)?;
        for flag in harness::clashes(&plan, &args) {
            eprintln!(
                "{} `{flag}` is already set by arc for {}. Your copy goes to the tool too, and it may override the exchange setup.",
                style("note:").yellow().bold(),
                tool.name
            );
        }
        if tool.kind == Kind::LaunchAfterSetup {
            eprintln!(
                "{} {} needs one-time setup. If it fails to find the provider, run `arc connect {}`.",
                style("note:").yellow().bold(),
                tool.name,
                tool.id
            );
        }
        announce(tool.name, &models.label(), &launch);
        if let Some(link) = &project {
            eprintln!(
                "{} calls count toward the project {}",
                style("arc").color256(crate::ui::BLUE).bold(),
                style(&link.slug).bold()
            );
        }
        if launch.filter.is_some() && !tool.caps.model_filter {
            eprintln!(
                "{} {} does not read the model list when it starts, so the filter does not change its list. \
                 Use `arc connect {}` for its setup.",
                style("note:").yellow().bold(),
                tool.name,
                tool.id
            );
        }
        if launch.effort.is_some() && !tool.caps.effort {
            eprintln!(
                "{} {} sets its own reasoning effort, so `arc config effort` does not change it.",
                style("note:").yellow().bold(),
                tool.name
            );
        }
        let install = tool.install().unwrap_or("see the tool's own documentation");
        let cap = launch.effective_cap_usd();
        if let Some(layer) = &settings.layer
            && !layer.current().is_empty()
        {
            eprintln!(
                "{} settings of the project from {}",
                style("arc").color256(crate::ui::BLUE).bold(),
                layer.path.display()
            );
            if let (Some(_), Some(display)) = (&layer.current().workspace, settings.workspace_display())
            {
                eprintln!(
                    "{} spending from {} (the project pins it)",
                    style("arc").color256(crate::ui::BLUE).bold(),
                    style(display).bold()
                );
            }
        }
        if repo.is_some() {
            trust::require(settings)?;
        }
        let worktree = match (repo, worktree_name) {
            (Some(repo), Some(name)) => {
                let base = request.base.or(settings_worktree.base.clone());
                let worktree = repo.create(&worktree::Options {
                    name: name.as_deref(),
                    tool: tool.id,
                    base: base.as_deref(),
                })?;
                worktree.prepare(&settings_worktree.copy, settings_worktree.setup.as_deref())?;
                Some(worktree)
            }
            _ => None,
        };
        let keep = request.keep.or(settings_worktree.keep).unwrap_or(false);
        let run_dir = worktree.as_ref().map(|worktree| worktree.run_dir());
        let started = session::now_secs();
        // A worktree can hold the files of another branch.
        let checked = match run_dir.as_deref() {
            Some(run_dir) => refuse_own_keys(tool, claude_home.as_ref(), &home, run_dir).await,
            None => Ok(()),
        };
        let result = match checked {
            Ok(()) => {
                supervise(
                    command(&plan, &args, run_dir.as_deref()),
                    &plan.program,
                    install,
                )
                .await
            }
            Err(e) => Err(e),
        };
        Ok((result, worktree, keep, recorder, project, cap, started))
    }
    .await;
    let session_key_id = session.as_ref().map(|s| s.id().to_string());
    // A person waits for both answers, so they travel together. The saved key
    // reads the receipt, so the end of the session key does not stop the read.
    let (receipt, ()) = tokio::join!(
        async {
            match &ran {
                Ok((Ok(_), .., started)) => {
                    session::receipt_since(settings, *started, session_key_id.as_deref()).await
                }
                _ => None,
            }
        },
        async {
            if let Some(session) = session {
                session.revoke().await;
            }
        }
    );
    let (result, worktree, keep, recorder, project, cap, started) = ran?;
    if let Some(worktree) = worktree {
        worktree.finish(keep);
    }
    if let Some(recorder) = recorder {
        report_recording(&project, recorder.finish().await);
    }
    let code = result?;
    if let Some(home) = &claude_home {
        home.save_choice(settings);
    }
    finish(settings, tool, &models.label(), cap, started, receipt);
    Ok(code)
}

/// Starts the recording proxy when this run is for a project that the person
/// allowed to record. A recorder that cannot start never stops the run.
async fn start_recording(
    settings: &Settings,
    tool: &Tool,
    project: Option<&ProjectLink>,
    no_record: bool,
) -> Option<Recorder> {
    let link = project.filter(|_| !no_record && tool.kind == Kind::Launch)?;
    let store = Store::of(&settings.path, &link.slug);
    if store.consent().is_none() && wants_recording(settings) {
        offer_recording(settings, &link.slug);
        if store.consent().is_none() {
            eprintln!(
                "{}",
                style("Set `record = false` in .arc/config.toml to stop being asked.").dim()
            );
        }
    }
    store.consent()?;
    match Recorder::start(&settings.base_url, store, Some(tool.id)).await {
        Ok(recorder) => {
            eprintln!(
                "{} recording your prompts for {} (`arc record off` stops it)",
                style("arc").color256(crate::ui::BLUE).bold(),
                style(&link.slug).bold()
            );
            Some(recorder)
        }
        Err(e) => {
            eprintln!(
                "{} cannot start the recorder, so this run records nothing: {e:#}",
                style("note:").yellow().bold()
            );
            None
        }
    }
}

/// The project file says that this project records prompts.
fn wants_recording(settings: &Settings) -> bool {
    settings
        .layer
        .as_ref()
        .is_some_and(|layer| layer.current().record == Some(true))
}

/// The project file asks for recording, and this computer has no consent yet.
/// A person at a terminal reads the notice and decides. Anyone else records
/// nothing. A no asks again on the next run until the file says `record = false`.
fn offer_recording(settings: &Settings, slug: &str) {
    if !crate::ui::interactive() {
        return;
    }
    eprintln!(
        "{} this project records prompts, and this computer has not agreed yet.",
        style("arc").color256(crate::ui::BLUE).bold()
    );
    if let Err(e) = crate::commands::record::enable(settings, Some(slug)) {
        eprintln!("{} {e:#}", style("note:").yellow().bold());
    }
}

fn report_recording(project: &Option<ProjectLink>, summary: Summary) {
    let slug = project
        .as_ref()
        .map_or("the project", |link| link.slug.as_str());
    if summary.recorded > 0 {
        eprintln!(
            "{} queued {} prompt{} for {slug}{}. Read them with `arc record review`.",
            style("arc").color256(crate::ui::BLUE).bold(),
            summary.recorded,
            if summary.recorded == 1 { "" } else { "s" },
            if summary.held > 0 {
                format!(", {} held for a possible secret", summary.held)
            } else {
                String::new()
            }
        );
    }
    if let Some(failure) = summary.failure {
        eprintln!(
            "{} cannot save a prompt, so some prompts are missing: {failure}",
            style("note:").yellow().bold()
        );
    }
}

/// Remembers the session, and prints what the exchange settled during it when
/// a person is watching. The receipt is the exchange's own record, so it
/// states the charge and does not estimate it.
fn finish(
    settings: &Settings,
    tool: &Tool,
    model: &str,
    cap: Option<f64>,
    started: u64,
    receipt: Option<session::Receipt>,
) {
    session::remember(
        settings,
        LastSession {
            tool: tool.id.to_string(),
            model: model.to_string(),
            cap_usd: cap,
            at: started,
            requests: receipt.as_ref().map(|r| r.requests),
            charged_usd: receipt.as_ref().map(|r| r.charged_usd),
        },
    );
    let Some(receipt) = receipt.filter(|r| r.requests > 0) else {
        return;
    };
    if !std::io::stderr().is_terminal() {
        return;
    }
    eprintln!(
        "{} session settled",
        style("arc").color256(crate::ui::BLUE).bold()
    );
    for line in receipt.lines(cap) {
        eprintln!("  {line}");
    }
}

/// Runs any program with the exchange in its environment, for a library or a
/// script that reads `OPENAI_BASE_URL` and the like.
pub async fn exec(
    settings: &Settings,
    model: Option<String>,
    cap_usd: Option<f64>,
    argv: Vec<String>,
) -> Result<i32> {
    let (program, args) = argv.split_first().context("give a command after `--`")?;
    let key = key_check::checked_key(settings).await?;
    let session = session::key::mint(settings, key, "exec").await;
    let key = session.as_ref().map_or(key, SessionKey::api_key);
    let model = settings.model_for_run(model.as_deref());
    let launch = launch(settings, &settings.base_url, key, &model, cap_usd, None);
    let plan = Plan {
        program: program.clone(),
        env: harness::library_env(&launch),
        ..Plan::default()
    };
    announce(program, &model, &launch);
    let result = supervise(
        command(&plan, args, None),
        program,
        "check the command name",
    )
    .await;
    if let Some(session) = session {
        session.revoke().await;
    }
    result
}

/// Runs the program of an add-on. With a key, the add-on gets a session key
/// that ends when the add-on stops.
pub async fn run_addon(
    settings: &Settings,
    name: &str,
    program: &Path,
    args: &[String],
    key: Option<&str>,
    env: impl FnOnce(Option<&str>) -> harness::env::Env,
) -> Result<i32> {
    let session = match key {
        Some(key) => session::key::mint(settings, key, name).await,
        None => None,
    };
    let mut command = Command::new(program);
    command.args(args);
    env(session.as_ref().map(SessionKey::api_key).or(key)).apply(&mut command);
    let result = supervise(command, name, &format!("arc enable {name}")).await;
    if let Some(session) = session {
        session.revoke().await;
    }
    result
}

fn command(plan: &Plan, extra: &[String], dir: Option<&Path>) -> Command {
    let mut command = Command::new(&plan.program);
    command.args(&plan.args).args(extra);
    plan.env.apply(&mut command);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    command
}

/// Stops a start in `dir` when a file of the person gives the tool a key or a
/// router that the plan cannot replace. The tool would send that key to the
/// exchange.
async fn refuse_own_keys(
    tool: &Tool,
    claude_home: Option<&claude_home::ClaudeHome>,
    home: &Path,
    dir: &Path,
) -> Result<()> {
    if let Some(claude_home) = claude_home {
        let mut files = claude::settings_files(home, &claude_home.dir, dir);
        files.extend(claude_home.settings.clone());
        claude::refuse_credential_settings(&files)?;
        claude::refuse_own_key(claude_home, dir, &files).await?;
    }
    if tool.id == harness::agents::aider::TOOL.id {
        harness::agents::aider::refuse_dotenv_keys(home, dir)?;
    }
    Ok(())
}

fn announce(name: &str, model: &str, launch: &Launch<'_>) {
    let cap = launch
        .effective_cap_usd()
        .map(|cap| format!(", cap {}/request", usd(cap)))
        .unwrap_or_default();
    let filter = launch
        .filter
        .map(|filter| format!(", models {filter}"))
        .unwrap_or_default();
    let effort = launch
        .effort
        .map(|effort| format!(", {effort} effort"))
        .unwrap_or_default();
    let window = launch
        .context_tokens
        .map(|tokens| format!(", {} window", models::tokens(tokens)))
        .unwrap_or_default();
    eprintln!(
        "{} {} on {}{}{}{}{}",
        style("arc").color256(crate::ui::BLUE).bold(),
        name,
        style(model).bold(),
        cap,
        effort,
        window,
        filter
    );
}

async fn supervise(mut command: Command, program: &str, install: &str) -> Result<i32> {
    let mut child = command.spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => {
            anyhow!("`{program}` is not installed or not on PATH. To install: {install}")
        }
        _ => anyhow::Error::new(e).context(format!("cannot start `{program}`")),
    })?;

    // The program owns the terminal. Ctrl-C reaches it directly, so this
    // process must outlive the signal and report the program's exit code.
    let swallow = tokio::spawn(async { while tokio::signal::ctrl_c().await.is_ok() {} });
    let status = child.wait().await.context("lost the child process")?;
    swallow.abort();
    Ok(exit_code(status))
}

/// Writes the files that a plan names, under the home directory. They hold no
/// key. A file with the same content is left alone.
fn write_files(plan: &Plan) -> Result<()> {
    if plan.files.is_empty() {
        return Ok(());
    }
    let home = PathBuf::from(std::env::var("HOME").context("HOME is not set")?);
    for file in &plan.files {
        let path = home.join(&file.home_path);
        if std::fs::read_to_string(&path).is_ok_and(|current| current == file.contents) {
            continue;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create {}", dir.display()))?;
        }
        std::fs::write(&path, &file.contents)
            .with_context(|| format!("cannot write {}", path.display()))?;
        eprintln!(
            "{} wrote {}",
            style("arc").color256(crate::ui::BLUE).bold(),
            path.display()
        );
    }
    Ok(())
}

#[cfg(unix)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|s| 128 + s))
        .unwrap_or(1)
}

#[cfg(not(unix))]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn resolve(saved: Option<&str>, typed: Option<&str>, spec: Option<&str>) -> Result<Models> {
        let config = Config {
            model: saved.map(str::to_string),
            ..Config::default()
        };
        let settings = Settings::resolve(config, "c".into(), |_| None);
        let spec = spec.map(|text| Spec::parse(text).unwrap().unwrap());
        Models::resolve(&settings, find_tool("claude").unwrap(), typed, spec)
    }

    fn models(main: &str, subagent: Option<&str>) -> Models {
        Models {
            main: main.to_string(),
            subagent: subagent.map(str::to_string),
            auto_mode: None,
        }
    }

    #[test]
    fn the_saved_subagent_and_auto_mode_models_fill_what_the_run_does_not_name() {
        let config = Config {
            subagent_model: Some("kimi-k3.1-pro".to_string()),
            auto_mode_model: Some("claude-haiku-5-5".to_string()),
            ..Config::default()
        };
        let settings = Settings::resolve(config, "c".into(), |_| None);
        let run = |tool: &str, typed: Option<&str>, spec: Option<&str>| {
            let spec = spec.map(|text| match tool {
                "opencode" => Spec::parse_uniform(text).unwrap().unwrap(),
                _ => Spec::parse(text).unwrap().unwrap(),
            });
            Models::resolve(&settings, find_tool(tool).unwrap(), typed, spec).unwrap()
        };
        let haiku = Some("claude-haiku-5-5".to_string());
        let with = |main: &str, subagent: Option<&str>, auto_mode: &Option<String>| Models {
            auto_mode: auto_mode.clone(),
            ..models(main, subagent)
        };
        assert_eq!(
            run("claude", None, None),
            with("claude-opus-5-5", Some("kimi-k3.1-pro"), &haiku)
        );
        assert_eq!(
            run("claude", None, Some("opus")),
            with("claude-opus-5-5", Some("kimi-k3.1-pro"), &haiku),
            "a lone main takes the saved subagent model"
        );
        assert_eq!(
            run("claude", None, Some("opus/auto")),
            with("claude-opus-5-5", Some("architect.auto"), &haiku),
            "a named subagent model wins"
        );
        assert_eq!(
            run("claude", Some("glm"), None),
            with("glm-5.3", None, &haiku),
            "--model runs everything but the auto mode checks"
        );
        assert_eq!(
            run("opencode", None, Some("glm")),
            models("glm-5.3", Some("kimi-k3.1-pro"))
        );
        assert_eq!(
            run("opencode", None, None),
            models("architect.auto", Some("kimi-k3.1-pro"))
        );
        assert_eq!(run("opencode", Some("glm"), None), models("glm-5.3", None));
        assert_eq!(
            run("codex", None, None),
            models("architect.auto", None),
            "a tool with no subagent model ignores the saved one"
        );
    }

    #[test]
    fn claude_code_models() {
        let split = models("claude-opus-5-5", Some("architect.auto"));
        let one = models("architect.auto", None);
        assert_eq!(resolve(None, None, None).unwrap(), split);
        assert_eq!(resolve(None, Some("architect/auto"), None).unwrap(), one);
        assert_eq!(
            resolve(Some("deepseek-v4.1-flash"), None, None).unwrap(),
            models("deepseek-v4.1-flash", Some("architect.auto")),
            "a saved model runs the main agent, as a /model choice does"
        );
        assert_eq!(
            resolve(Some("deepseek-v4.1-flash"), Some("architect/auto"), None).unwrap(),
            one,
            "--model runs everything"
        );
        assert_eq!(
            resolve(Some("architect.auto"), None, Some("fable/auto")).unwrap(),
            models("claude-fable-5-1", Some("architect.auto"))
        );
        assert!(resolve(None, Some("architect.auto"), Some("opus/auto")).is_err());
        assert_eq!(
            resolve(None, Some("kimi"), None).unwrap(),
            models("kimi-k3.1-pro", None),
            "--model takes an alias"
        );
    }

    #[test]
    fn opencode_models() {
        let settings = Settings::resolve(Config::default(), "c".into(), |_| None);
        let resolve = |spec: Option<&str>| {
            let spec = spec.map(|text| Spec::parse_uniform(text).unwrap().unwrap());
            Models::resolve(&settings, find_tool("opencode").unwrap(), None, spec).unwrap()
        };
        assert_eq!(
            resolve(Some("kimi")),
            models("kimi-k3.1-pro", Some("kimi-k3.1-pro"))
        );
        assert_eq!(
            resolve(Some("kimi/auto")),
            models("kimi-k3.1-pro", Some("architect.auto"))
        );
        assert_eq!(resolve(None), models("architect.auto", None));
    }

    #[test]
    fn the_menus_resume_the_last_session() {
        let mut settings = Settings::resolve(Config::default(), "c".into(), |_| None);
        assert!(resume_request(&settings).is_err(), "no session yet");
        settings.config.last_session = Some(LastSession {
            tool: "codex".to_string(),
            model: "gpt-5".to_string(),
            cap_usd: Some(0.5),
            at: 0,
            requests: None,
            charged_usd: None,
        });
        let request = resume_request(&settings).unwrap();
        assert_eq!(request.tool.id, "codex");
        assert_eq!(request.model.as_deref(), Some("gpt-5"));
        assert_eq!(request.cap_usd, Some(0.5));
        settings.config.last_session.as_mut().unwrap().tool = "nothing".to_string();
        assert!(resume_request(&settings).is_err(), "an unknown tool");
    }

    fn card(id: &str, window: u64, output: u64) -> models::Card {
        models::Card {
            id: id.to_string(),
            match_type: "exact".to_string(),
            job_kind: None,
            family: vec![],
            max_input_tokens: window,
            max_tokens: output,
            supported_parameters: vec![],
        }
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn model_arg_comes_off_the_front() {
        let aliases = Default::default();
        let claude = find_tool("claude").unwrap();
        let (args, spec) =
            split_model_arg(claude, strings(&["opus/auto", "-p"]), &aliases).unwrap();
        assert_eq!(args, strings(&["-p"]));
        assert_eq!(spec.unwrap().main, "claude-opus-5-5");
        let (args, spec) = split_model_arg(claude, strings(&["--verbose"]), &aliases).unwrap();
        assert_eq!(args, strings(&["--verbose"]));
        assert!(spec.is_none());
    }

    #[test]
    fn resume_arguments_stay_in_front_of_the_rest() {
        let aliases = Default::default();
        let claude = find_tool("claude").unwrap();
        let resume = claude.caps.resume.unwrap();
        let mut args: Vec<String> = resume.iter().map(|arg| arg.to_string()).collect();
        args.push("opus/auto".to_string());
        args.push("-p".to_string());
        let (rest, spec) = split_model_arg(claude, args, &aliases).unwrap();
        assert!(spec.is_some());
        let mut expect: Vec<String> = resume.iter().map(|arg| arg.to_string()).collect();
        expect.push("-p".to_string());
        assert_eq!(rest, expect);
    }

    #[test]
    fn opencode_reads_a_folder_as_a_folder() {
        let aliases = Default::default();
        let opencode = find_tool("opencode").unwrap();
        let folder = std::env::temp_dir().display().to_string();
        let (args, spec) = split_model_arg(opencode, vec![folder.clone()], &aliases).unwrap();
        assert_eq!(args, vec![folder]);
        assert!(spec.is_none());
        let (args, spec) = split_model_arg(opencode, strings(&["kimi/auto"]), &aliases).unwrap();
        assert!(args.is_empty());
        assert!(spec.is_some());
    }

    #[test]
    fn worktree_flags_beat_the_setting() {
        let tool = find_tool("claude").unwrap();
        let on = crate::config::project::WorktreeSettings {
            enabled: Some(true),
            ..Default::default()
        };
        let off = crate::config::project::WorktreeSettings::default();
        let request = Request::new(tool);
        assert_eq!(worktree_choice(&request, &on).unwrap(), Some(None));
        assert_eq!(worktree_choice(&request, &off).unwrap(), None);
        let named = Request {
            worktree: Some(Some("fix".to_string())),
            ..Request::new(tool)
        };
        assert_eq!(
            worktree_choice(&named, &off).unwrap(),
            Some(Some("fix".to_string()))
        );
        let none = Request {
            no_worktree: true,
            ..Request::new(tool)
        };
        assert_eq!(worktree_choice(&none, &on).unwrap(), None);
    }

    #[test]
    fn worktree_options_need_a_worktree() {
        let tool = find_tool("claude").unwrap();
        let off = crate::config::project::WorktreeSettings::default();
        let request = Request {
            base: Some("main".to_string()),
            ..Request::new(tool)
        };
        assert!(worktree_choice(&request, &off).is_err());
        let request = Request {
            keep: Some(true),
            ..Request::new(tool)
        };
        assert!(worktree_choice(&request, &off).is_err());
    }

    #[test]
    fn limits_come_from_one_catalog() {
        let cards = vec![card("big", 1_000_000, 64_000), card("small", 200_000, 0)];
        let settings = Settings::resolve(Config::default(), "c".into(), |_| None);
        assert_eq!(
            long_names(Some(&cards), &["big", "small", "unknown"]),
            vec!["big".to_string()]
        );
        assert!(long_names(None, &["big"]).is_empty());
        let (window, output) = limits_for(&settings, Some(&cards), "big");
        assert_eq!(window, Some(1_000_000));
        assert!(output.is_some());
        assert_eq!(limits_for(&settings, None, "big"), (None, None));
        let saved = Config {
            context_tokens: Some(123),
            ..Config::default()
        };
        let settings = Settings::resolve(saved, "c".into(), |_| None);
        assert_eq!(limits_for(&settings, Some(&cards), "big").0, Some(123));
    }
}
