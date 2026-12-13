//! `arc desktop`: set up a desktop app to buy from the exchange.
//!
//! A desktop app does not get the environment of a shell, so `arc claude`
//! cannot reach it. Each app reads its provider from a file, and this command
//! writes that file. Codex and Claude Desktop run `arc desktop key` to get the
//! key, so their files hold no key. Conductor and Zed read only variables,
//! and OpenCode reads a file, so `arc` writes the key for them where only its
//! owner can read it, except in Zed's settings file. Herdr has no provider of
//! its own: its agent menu starts each agent through `arc`, so its file holds
//! no key.

use crate::config::{Settings, write_private};
use crate::harness::{KEY_VAR, Kind, Launch, Plan, Tool};
use crate::models::Card;
use anyhow::{Context, Result, anyhow, bail};
use console::style;
use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use toml_edit::{Array, DocumentMut, Item, Table};

/// The name of the provider in each settings file.
const PROVIDER: &str = "architect";

/// The arguments that make `arc` print the saved key and nothing else.
const KEY_ARGS: [&str; 2] = ["desktop", "key"];

/// A desktop app that `arc desktop` can set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum App {
    /// The Codex app, the Codex IDE extension and the `codex` CLI. All of
    /// them read `~/.codex/config.toml`.
    Codex,
    Conductor,
    /// The Code tab of the Claude desktop app.
    #[value(alias = "claude-desktop")]
    Claude,
    /// The OpenCode desktop app and the `opencode` CLI. Both read
    /// `~/.config/opencode/opencode.json`.
    Opencode,
    /// The Claude Agent of Zed's external agents.
    Zed,
    /// The agent menu of Herdr, which runs each agent through `arc`.
    Herdr,
}

impl App {
    pub const ALL: [App; 6] = [
        Self::Codex,
        Self::Conductor,
        Self::Claude,
        Self::Opencode,
        Self::Zed,
        Self::Herdr,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Conductor => "Conductor",
            Self::Claude => "Claude Desktop",
            Self::Opencode => "OpenCode",
            Self::Zed => "Zed",
            Self::Herdr => "Herdr",
        }
    }

    /// The tool whose plan the app copies, or `None` for an app that starts
    /// `arc` itself.
    fn tool(self) -> Option<&'static str> {
        match self {
            Self::Codex => Some("codex"),
            Self::Opencode => Some("opencode"),
            Self::Conductor | Self::Claude | Self::Zed => Some("claude-code"),
            Self::Herdr => None,
        }
    }

    /// Whether the files of the app hold the key itself.
    fn stores_key(self) -> bool {
        matches!(self, Self::Conductor | Self::Opencode | Self::Zed)
    }
}

/// The files of each app, under one home folder and one `arc` folder.
struct Paths {
    home: PathBuf,
    arc_dir: PathBuf,
}

impl Paths {
    fn new(settings: &Settings) -> Result<Self> {
        let home = super::mcp::home()?;
        let arc_dir = settings
            .path
            .parent()
            .map(Path::to_path_buf)
            .context("the config file has no folder")?;
        Ok(Self { home, arc_dir })
    }

    fn codex_config(&self) -> PathBuf {
        std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.join(".codex"))
            .join("config.toml")
    }

    fn conductor_settings(&self) -> PathBuf {
        self.home.join(".conductor").join("settings.toml")
    }

    fn conductor_env(&self) -> PathBuf {
        self.arc_dir.join("conductor.env")
    }

    fn claude_import(&self) -> PathBuf {
        self.arc_dir.join("claude-desktop.json")
    }

    /// `opencode.json`, or `opencode.jsonc` when only that one exists.
    fn opencode_config(&self) -> PathBuf {
        let dir = self.home.join(".config").join("opencode");
        let json = dir.join("opencode.json");
        let jsonc = dir.join("opencode.jsonc");
        if !json.exists() && jsonc.exists() {
            jsonc
        } else {
            json
        }
    }

    fn opencode_key(&self) -> PathBuf {
        self.arc_dir.join("opencode.key")
    }

    fn zed_settings(&self) -> PathBuf {
        self.home.join(".config").join("zed").join("settings.json")
    }

    fn herdr_dir(&self) -> PathBuf {
        self.home.join(".config").join("herdr-app")
    }

    fn herdr_programs(&self) -> PathBuf {
        self.herdr_dir().join("programs.json")
    }
}

/// The plan that `arc <tool>` would start, with the saved models, cap,
/// filter, rules and project tag.
fn plan_for(
    settings: &Settings,
    tool: &'static Tool,
    api_key: &str,
    model: Option<&str>,
    cap: Option<f64>,
    catalog: &[Card],
) -> Result<Plan> {
    let models = crate::launch::Models::resolve(settings, tool, model, None)?;
    let filter = settings.model_filter(None)?;
    let project = crate::record::link::resolve(settings, None)?;
    let launch = Launch {
        base_url: &settings.base_url,
        api_key,
        model: &models.main,
        subagent_model: models.subagent.as_deref(),
        auto_mode_model: models.auto_mode.as_deref(),
        cap_usd: cap.or(settings.config.cap_usd),
        filter: filter.as_deref(),
        ttft_ms: settings.config.ttft_ms,
        rules: settings.config.rules.as_deref(),
        tag: project.as_ref().map(|link| link.tag.as_str()),
        context_tokens: settings.config.context_tokens,
        output_tokens: None,
        effort: settings.config.effort.as_deref(),
        catalog,
        long_context: &[],
        claude_home: None,
        claude_start: Default::default(),
        add_mcp: false,
    };
    tool.plan(&launch)
        .with_context(|| format!("{} has no plan", tool.name))
}

/// The absolute path of this `arc`. A desktop app does not search the `PATH`
/// of a shell, so a bare `arc` is not found.
fn arc_path() -> Result<String> {
    let exe = std::env::current_exe().context("cannot find the path of arc")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    Ok(exe.display().to_string())
}

/// `arc desktop`: which apps use the exchange.
pub fn status(settings: &Settings) -> Result<()> {
    let paths = Paths::new(settings)?;
    for app in App::ALL {
        let (done, path) = match app {
            App::Codex => {
                let path = paths.codex_config();
                let done = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.parse::<DocumentMut>().ok())
                    .is_some_and(|doc| {
                        doc.get("model_providers")
                            .and_then(|p| p.get(PROVIDER))
                            .is_some()
                    });
                (done, path)
            }
            App::Conductor => {
                let path = paths.conductor_settings();
                let env = paths.conductor_env().display().to_string();
                let done = std::fs::read_to_string(&path)
                    .is_ok_and(|text| conductor_files(&text).contains(&env));
                (done, path)
            }
            App::Claude => {
                let path = paths.claude_import();
                (path.is_file(), path)
            }
            App::Opencode => {
                let path = paths.opencode_config();
                let done = jsonc_get(read(&path)?.as_deref(), &["provider", PROVIDER]).is_some();
                (done, path)
            }
            App::Zed => {
                let path = paths.zed_settings();
                let done = jsonc_get(read(&path)?.as_deref(), &ZED_ENV)
                    .and_then(|env| env.get("ANTHROPIC_BASE_URL").cloned())
                    .is_some();
                (done, path)
            }
            App::Herdr => {
                let path = paths.herdr_programs();
                let done = jsonc_get(read(&path)?.as_deref(), &["programs"])
                    .and_then(|programs| programs.as_object().cloned())
                    .is_some_and(|programs| {
                        programs.iter().any(|(key, entry)| herdr_owns(key, entry))
                    });
                (done, path)
            }
        };
        let mark = if done {
            style("✓").green()
        } else {
            style("·").dim()
        };
        println!(
            "  {mark} {:<15} {}",
            app.label(),
            style(path.display()).dim()
        );
    }
    println!(
        "\n{}",
        style(
            "Set one up with `arc desktop <app>`: codex, conductor, claude, opencode, zed or herdr."
        )
        .dim()
    );
    Ok(())
}

/// `arc desktop key`: prints the saved key for the credential helper of an app.
/// Standard output holds the key and nothing else.
pub fn key(settings: &Settings) -> Result<()> {
    println!("{}", settings.require_key()?);
    Ok(())
}

/// `arc desktop <app>`: writes the settings of the app.
pub async fn setup(
    settings: &Settings,
    app: App,
    model: Option<&str>,
    cap: Option<f64>,
    print: bool,
) -> Result<()> {
    let paths = Paths::new(settings)?;
    let arc = arc_path()?;
    // The plans of the apps that run `arc desktop key` get a stand-in, and so
    // does a plan that `--print` shows.
    let key = settings.require_key()?;
    let Some(tool_id) = app.tool() else {
        let path = paths.herdr_programs();
        let icons = paths.herdr_dir().join("icons");
        let agents: Vec<&Tool> = crate::harness::all()
            .iter()
            .copied()
            .filter(|tool| tool.kind == Kind::Launch && crate::session::installed(tool))
            .collect();
        if agents.is_empty() {
            bail!("no agent that `arc` starts is on PATH; `arc tools` lists them");
        }
        let entries = herdr_entries(&agents, &arc, model, cap, |icon| icons.join(icon).is_file());
        let text = herdr_set(read(&path)?.as_deref(), &entries)?;
        return finish(app, &paths, &[Change::AppFile { path, text }], print);
    };
    let tool = crate::launch::find_tool(tool_id)?;
    let api_key = if app.stores_key() && !print { key } else { "" };
    let catalog = if tool.caps.catalog {
        let filter = settings.model_filter(None)?;
        crate::models::fetch_with_routers(
            settings,
            filter.as_deref(),
            std::time::Duration::from_secs(3),
        )
        .await
        .unwrap_or_else(|e| {
            eprintln!(
                "{} cannot read the model list, so {} lists the chosen model only: {e:#}",
                style("note:").yellow().bold(),
                app.label()
            );
            vec![]
        })
    } else {
        vec![]
    };
    let plan = plan_for(settings, tool, api_key, model, cap, &catalog)?;
    let changes = match app {
        App::Codex => {
            let path = paths.codex_config();
            let text = codex_set(read(&path)?.as_deref(), &plan, &arc)?;
            vec![Change::AppFile { path, text }]
        }
        App::Conductor => {
            let env_path = paths.conductor_env();
            let settings_path = paths.conductor_settings();
            let text = conductor_set(read(&settings_path)?.as_deref(), &env_path)?;
            vec![
                Change::Private {
                    path: env_path,
                    text: conductor_env(&plan),
                },
                Change::AppFile {
                    path: settings_path,
                    text,
                },
            ]
        }
        App::Opencode => {
            let path = paths.opencode_config();
            let key_path = paths.opencode_key();
            let text = opencode_set(read(&path)?.as_deref(), &plan, &key_path)?;
            vec![
                Change::Key {
                    path: key_path,
                    key: api_key.to_string(),
                },
                Change::AppFile { path, text },
            ]
        }
        App::Zed => {
            let path = paths.zed_settings();
            let text = zed_set(read(&path)?.as_deref(), &plan)?;
            vec![Change::AppFile { path, text }]
        }
        App::Claude => {
            let path = paths.claude_import();
            let text =
                serde_json::to_string_pretty(&claude_config(&settings.base_url, &plan, &arc))?
                    + "\n";
            vec![Change::Private { path, text }]
        }
        App::Herdr => unreachable!("Herdr has no tool, so it returned above"),
    };
    finish(app, &paths, &changes, print)
}

/// Shows the changes for `--print`, or writes them and says what to do next.
fn finish(app: App, paths: &Paths, changes: &[Change], print: bool) -> Result<()> {
    if print {
        for change in changes {
            change.show();
        }
        return Ok(());
    }
    println!("{} {}", style("Setting up").bold(), app.label());
    for change in changes {
        change.apply()?;
    }
    for line in after(app, paths) {
        println!("  {line}");
    }
    Ok(())
}

/// `arc desktop remove <app>`: takes out what `arc desktop <app>` wrote.
pub fn remove(settings: &Settings, app: App, print: bool) -> Result<()> {
    let paths = Paths::new(settings)?;
    let mut changes = vec![];
    match app {
        App::Codex => {
            let path = paths.codex_config();
            if let Some(old) = read(&path)? {
                let backup = read(&backup_path(&path))?;
                changes.push(Change::AppFile {
                    text: codex_remove(&old, backup.as_deref())?,
                    path,
                });
            }
        }
        App::Conductor => {
            let path = paths.conductor_settings();
            if let Some(old) = read(&path)? {
                changes.push(Change::AppFile {
                    text: conductor_remove(&old, &paths.conductor_env())?,
                    path,
                });
            }
            changes.push(Change::Delete(paths.conductor_env()));
        }
        App::Claude => changes.push(Change::Delete(paths.claude_import())),
        App::Opencode => {
            let path = paths.opencode_config();
            if let Some(old) = read(&path)? {
                let backup = read(&backup_path(&path))?;
                changes.push(Change::AppFile {
                    text: opencode_remove(&old, backup.as_deref())?,
                    path,
                });
            }
            changes.push(Change::Delete(paths.opencode_key()));
        }
        App::Zed => {
            let path = paths.zed_settings();
            if let Some(old) = read(&path)? {
                let backup = read(&backup_path(&path))?;
                changes.push(Change::AppFile {
                    text: zed_remove(&old, backup.as_deref())?,
                    path,
                });
            }
        }
        App::Herdr => {
            let path = paths.herdr_programs();
            if let Some(old) = read(&path)? {
                changes.push(Change::AppFile {
                    text: herdr_remove(&old)?,
                    path,
                });
            }
        }
    }
    if print {
        for change in &changes {
            change.show();
        }
        return Ok(());
    }
    for change in &changes {
        change.apply()?;
    }
    println!(
        "  {} removed the exchange from {}",
        style("✓").green(),
        app.label()
    );
    let restart = match app {
        App::Codex => "Quit and reopen the Codex app.",
        App::Conductor => "Quit and reopen Conductor.",
        App::Opencode => "Quit and reopen OpenCode.",
        App::Zed => "Start a new Claude Agent thread in Zed.",
        App::Herdr => "Herdr reads the file at once. Agents that run now keep running.",
        App::Claude => {
            "In Claude Desktop, choose the Anthropic sign-in on the sign-in screen, or delete the `configLibrary` folder of Claude-3p."
        }
    };
    println!("  {restart}");
    Ok(())
}

/// The copy of a settings file from before the first change of `arc`.
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".arc-backup");
    path.with_file_name(name)
}

fn read(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// One file that a setup or a removal writes.
enum Change {
    /// A settings file of the app. The first change saves a copy next to it.
    AppFile {
        path: PathBuf,
        text: String,
    },
    /// A file of `arc` that holds only the key.
    Key {
        path: PathBuf,
        key: String,
    },
    /// A file of `arc` that only its owner can read.
    Private {
        path: PathBuf,
        text: String,
    },
    Delete(PathBuf),
}

impl Change {
    fn show(&self) {
        match self {
            Self::AppFile { path, text } | Self::Private { path, text } => {
                println!("{}", style(format!("# {}", path.display())).bold());
                println!("{}", redact(text));
            }
            Self::Key { path, .. } => {
                println!("{}", style(format!("# {}", path.display())).bold());
                println!("<your key>");
            }
            Self::Delete(path) => println!("delete {}", path.display()),
        }
    }

    fn apply(&self) -> Result<()> {
        match self {
            Self::AppFile { path, text } => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let backup = backup_path(path);
                if path.is_file() && !backup.exists() {
                    std::fs::copy(path, &backup)
                        .with_context(|| format!("cannot copy {}", path.display()))?;
                }
                std::fs::write(path, text)
                    .with_context(|| format!("cannot write {}", path.display()))?;
                println!("  {} wrote {}", style("✓").green(), path.display());
            }
            Self::Private { path, text } => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                write_private(path, text)?;
                println!("  {} wrote {}", style("✓").green(), path.display());
            }
            Self::Key { path, key } => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                write_private(path, key)?;
                println!("  {} wrote {}", style("✓").green(), path.display());
            }
            Self::Delete(path) => match std::fs::remove_file(path) {
                Ok(()) => println!("  {} deleted {}", style("✓").green(), path.display()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(e).with_context(|| format!("cannot delete {}", path.display()));
                }
            },
        }
        Ok(())
    }
}

/// Hides the value of each line that holds a key, for `--print`.
fn redact(text: &str) -> String {
    let secret = |name: &str| {
        let name = name.trim().trim_matches('"');
        name.ends_with("AUTH_TOKEN") || name.ends_with(KEY_VAR)
    };
    text.lines()
        .map(|line| {
            if let Some((name, _)) = line.split_once("\":").filter(|(n, _)| secret(n)) {
                format!("{name}\": \"<your key>\",")
            } else if let Some((name, _)) = line.split_once('=').filter(|(n, _)| secret(n)) {
                format!("{name}=<your key>")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What to do in the app after the files are written.
fn after(app: App, paths: &Paths) -> Vec<String> {
    match app {
        App::Codex => vec![
            "Quit and reopen the Codex app. The `codex` CLI and the IDE extension use the exchange too.".into(),
            "Undo with `arc desktop remove codex`.".into(),
        ],
        App::Conductor => vec![
            "Quit and reopen Conductor.".into(),
            "In Settings → Agents → Claude Code, keep CLI auth, and take ANTHROPIC_API_KEY out of Settings → Environment.".into(),
            "Run `arc desktop codex` too, so Codex chats in Conductor use the exchange.".into(),
            "Undo with `arc desktop remove conductor`.".into(),
        ],
        App::Claude => vec![
            "Claude Desktop loads this file only through its own window. In Claude Desktop:".into(),
            "  1. Help → Troubleshooting → Enable Developer Mode".into(),
            "  2. Developer → Configure Third-Party Inference…".into(),
            format!(
                "  3. Open the picker at the top right, choose Import configuration…, and select {}",
                paths.claude_import().display()
            ),
            "  4. Apply Changes, then Relaunch now".into(),
            "The app then runs apart from your claude.ai account. Choose the Anthropic sign-in on the sign-in screen to go back.".into(),
        ],
        App::Opencode => vec![
            "Quit and reopen OpenCode. The `opencode` CLI uses the exchange too.".into(),
            "Undo with `arc desktop remove opencode`.".into(),
        ],
        App::Zed => vec![
            "Install Claude Agent from Zed's ACP registry if you have not, then start a new Claude Agent thread.".into(),
            "Zed's settings file now holds your key. Do not share or commit it.".into(),
            "Run `arc desktop codex` or `arc desktop opencode` too, for those agents in Zed.".into(),
            "Undo with `arc desktop remove zed`.".into(),
        ],
        App::Herdr => vec![
            "Herdr reads the file at once. Open + in the tab bar and choose an agent marked (Architect).".into(),
            "An agent keeps running when you close Herdr. Set a spend limit on the key to limit the total.".into(),
            "Run `arc desktop herdr` again after you install another agent.".into(),
            "Undo with `arc desktop remove herdr`.".into(),
        ],
    }
}

/// The prefix of the entries in Herdr's `programs.json` that `arc` owns.
const HERDR_PREFIX: &str = "arc-";

/// Whether `arc desktop herdr` wrote this entry of Herdr's `programs.json`:
/// its name is `arc-<tool id>` for a tool that `arc` starts, and it runs a
/// program named `arc`. An entry that a person named otherwise stays, even
/// when it runs `arc`.
fn herdr_owns(key: &str, entry: &Value) -> bool {
    let tool = key
        .strip_prefix(HERDR_PREFIX)
        .and_then(crate::harness::find)
        .filter(|tool| key == format!("{HERDR_PREFIX}{}", tool.id) && tool.kind.is_startable());
    tool.is_some()
        && entry
            .get("run")
            .and_then(|run| run.get(0))
            .and_then(Value::as_str)
            .and_then(|program| Path::new(program).file_stem())
            .is_some_and(|stem| stem == "arc")
}

/// One entry of Herdr's agent menu for each agent. Each entry runs
/// `arc <agent>`, with `--model` and `--cap` when they are given, so the
/// saved settings of `arc` apply at each start. `has_icon` says whether
/// Herdr ships an icon of that name.
fn herdr_entries(
    agents: &[&Tool],
    arc: &str,
    model: Option<&str>,
    cap: Option<f64>,
    has_icon: impl Fn(&str) -> bool,
) -> Vec<(String, Value)> {
    agents
        .iter()
        .filter_map(|tool| {
            let command = tool.program?;
            let mut run = vec![arc.to_string(), command.to_string()];
            if let Some(model) = model {
                run.extend(["--model".to_string(), model.to_string()]);
            }
            if let Some(cap) = cap {
                run.extend(["--cap".to_string(), cap.to_string()]);
            }
            let mut entry = json!({
                "name": format!("{} (Architect)", tool.name),
                "run": run,
            });
            let icon = format!("{command}.svg");
            if has_icon(&icon) {
                entry["icon"] = Value::from(format!("icons/{icon}"));
            }
            Some((format!("{HERDR_PREFIX}{}", tool.id), entry))
        })
        .collect()
}

/// Sets the entries in Herdr's `programs.json`, takes out an entry of `arc`
/// for an agent that is gone, and keeps the other entries and comments.
fn herdr_set(text: Option<&str>, entries: &[(String, Value)]) -> Result<String> {
    let root = parse_jsonc(text)?;
    let current = root.to_serde_value().unwrap_or_default();
    if let Some(programs) = current.get("programs").and_then(Value::as_object) {
        for (key, entry) in programs {
            let kept = entries.iter().any(|(name, _)| name == key);
            if !kept && herdr_owns(key, entry) {
                jsonc_remove(&root, &["programs", key]);
            }
        }
    }
    for (key, entry) in entries {
        jsonc_set(&root, &["programs", key], entry)?;
    }
    Ok(root.to_string())
}

/// Takes the entries of `arc` out of Herdr's `programs.json`.
fn herdr_remove(text: &str) -> Result<String> {
    let root = parse_jsonc(Some(text))?;
    let current = root.to_serde_value().unwrap_or_default();
    if let Some(programs) = current.get("programs").and_then(Value::as_object) {
        for (key, entry) in programs {
            if herdr_owns(key, entry) {
                jsonc_remove(&root, &["programs", key]);
            }
        }
    }
    remove_if_empty(&root, &["programs"]);
    Ok(root.to_string())
}

/// Sets the provider in a Codex config, with the settings that `arc codex`
/// passes with `-c`, and keeps every other setting and comment. Codex runs
/// `arc desktop key` for the key, in place of the variable of `arc codex`.
fn codex_set(text: Option<&str>, plan: &Plan, arc: &str) -> Result<String> {
    let mut doc: DocumentMut = text
        .unwrap_or_default()
        .parse()
        .context("~/.codex/config.toml is not valid TOML")?;
    for pair in plan.args.chunks(2) {
        let [flag, setting] = pair else {
            bail!("a Codex setting has no value");
        };
        if flag != "-c" {
            continue;
        }
        let (key, value) = setting
            .split_once('=')
            .with_context(|| format!("`{setting}` is not key=value"))?;
        if key.ends_with(".env_key") {
            continue;
        }
        let value: toml_edit::Value = value
            .parse()
            .with_context(|| format!("`{setting}` is not a TOML value"))?;
        set_dotted(&mut doc, key, value)?;
    }
    let mut auth = Table::new();
    auth.insert("command", toml_edit::value(arc));
    auth.insert(
        "args",
        toml_edit::value(KEY_ARGS.iter().copied().collect::<Array>()),
    );
    let provider = doc["model_providers"][PROVIDER]
        .as_table_mut()
        .context("model_providers.architect is not a table")?;
    provider.remove("env_key");
    provider.insert("auth", Item::Table(auth));
    Ok(doc.to_string())
}

/// Sets `a.b.c = value`, and makes each missing table on the way.
fn set_dotted(doc: &mut DocumentMut, key: &str, value: toml_edit::Value) -> Result<()> {
    let parts: Vec<&str> = key.split('.').collect();
    let (last, tables) = parts.split_last().context("an empty setting")?;
    let mut table = doc.as_table_mut();
    for part in tables {
        let item = table.entry(part).or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        });
        if let Some(inline) = item.as_inline_table() {
            *item = Item::Table(inline.clone().into_table());
        }
        table = item
            .as_table_mut()
            .with_context(|| format!("`{part}` in `{key}` is not a table"))?;
    }
    // Indexing keeps the key, and so the comments above it.
    table[*last] = Item::Value(value);
    Ok(())
}

/// The settings outside the provider table that a setup changes.
const CODEX_SETTINGS: [&str; 6] = [
    "model_provider",
    "model",
    "model_reasoning_effort",
    "web_search",
    "suppress_unstable_features_warning",
    "features.api_key_model_discovery",
];

/// Takes the provider out of a Codex config. When the config still names the
/// exchange, each setting that a setup changed gets its value from the copy
/// made before the first setup, or goes when the copy has none.
fn codex_remove(text: &str, backup: Option<&str>) -> Result<String> {
    let mut doc: DocumentMut = text
        .parse()
        .context("~/.codex/config.toml is not valid TOML")?;
    let before: DocumentMut = backup.unwrap_or_default().parse().unwrap_or_default();
    if doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER) {
        for key in CODEX_SETTINGS {
            let (table, name) = match key.split_once('.') {
                Some((table, name)) => (Some(table), name),
                None => (None, key),
            };
            let old = match table {
                Some(t) => before.get(t).and_then(|t| t.get(name)),
                None => before.get(name),
            }
            .and_then(Item::as_value)
            .cloned();
            let target = match table {
                Some(t) => doc.get_mut(t).and_then(Item::as_table_like_mut),
                None => Some(doc.as_table_mut() as &mut dyn toml_edit::TableLike),
            };
            let Some(target) = target else { continue };
            match old {
                Some(value) => {
                    if let Some(item) = target.get_mut(name) {
                        *item = Item::Value(value);
                    } else {
                        target.insert(name, Item::Value(value));
                    }
                }
                None => {
                    target.remove(name);
                }
            }
        }
        if doc
            .get("features")
            .and_then(Item::as_table_like)
            .is_some_and(|t| t.is_empty())
        {
            doc.remove("features");
        }
    }
    if let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(Item::as_table_like_mut)
    {
        providers.remove(PROVIDER);
        if providers.is_empty() {
            doc.remove("model_providers");
        }
    }
    Ok(doc.to_string())
}

/// The files in `environment_variable_files` of Conductor's settings.
fn conductor_files(text: &str) -> Vec<String> {
    text.parse::<DocumentMut>()
        .ok()
        .and_then(|doc| {
            doc.get("environment_variable_files")
                .and_then(Item::as_array)
                .map(|files| {
                    files
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
        })
        .unwrap_or_default()
}

/// Adds the variable file to Conductor's settings, and keeps the rest.
fn conductor_set(text: Option<&str>, env: &Path) -> Result<String> {
    let mut doc: DocumentMut = text
        .unwrap_or_default()
        .parse()
        .context("~/.conductor/settings.toml is not valid TOML")?;
    let env = env.display().to_string();
    let files = doc
        .entry("environment_variable_files")
        .or_insert_with(|| toml_edit::value(Array::new()))
        .as_array_mut()
        .context("environment_variable_files is not a list")?;
    if !files.iter().any(|v| v.as_str() == Some(&env)) {
        files.push(env);
    }
    Ok(doc.to_string())
}

fn conductor_remove(text: &str, env: &Path) -> Result<String> {
    let mut doc: DocumentMut = text
        .parse()
        .context("~/.conductor/settings.toml is not valid TOML")?;
    let env = env.display().to_string();
    if let Some(files) = doc
        .get_mut("environment_variable_files")
        .and_then(Item::as_array_mut)
    {
        files.retain(|v| v.as_str() != Some(&env));
    }
    Ok(doc.to_string())
}

/// Whether a variable is one that `arc claude` sets for Claude Code. The
/// variables of `arc` itself stay out, because the app does not run `arc`.
fn is_claude_var(name: &str) -> bool {
    name.starts_with("ANTHROPIC_") || name.starts_with("CLAUDE_CODE_")
}

/// The variables that `arc claude` sets for Claude Code. The recipe gives an
/// empty value to each credential variable that the plan does not set, so an
/// app that has only a list of values still clears it.
fn claude_vars(plan: &Plan) -> impl Iterator<Item = (&str, &str)> {
    plan.env.values().filter(|(name, _)| is_claude_var(name))
}

/// The variables that `arc claude` sets for Claude Code, as an env file.
fn conductor_env(plan: &Plan) -> String {
    let mut text =
        String::from("# Written by `arc desktop conductor`. Holds the key: keep it private.\n");
    for (name, value) in claude_vars(plan) {
        let quoted = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n");
        text.push_str(&format!("{name}=\"{quoted}\"\n"));
    }
    text
}

/// The path of the Claude Agent's variables in Zed's settings.
const ZED_ENV: [&str; 3] = ["agent_servers", "claude-acp", "env"];

/// Sets the variables of `arc claude` on Zed's Claude Agent, and keeps the
/// other settings and comments. Zed starts the agent with them.
fn zed_set(text: Option<&str>, plan: &Plan) -> Result<String> {
    let root = parse_jsonc(text)?;
    let entry = &ZED_ENV[..2];
    let current = root.to_serde_value().unwrap_or_default();
    if lookup(&current, entry)
        .and_then(|e| e.get("type"))
        .is_none()
    {
        jsonc_set(
            &root,
            &[entry[0], entry[1], "type"],
            &Value::from("registry"),
        )?;
    }
    for (name, value) in claude_vars(plan) {
        jsonc_set(
            &root,
            &[ZED_ENV[0], ZED_ENV[1], ZED_ENV[2], name],
            &Value::from(value),
        )?;
    }
    Ok(root.to_string())
}

/// Takes the variables of `arc claude` off Zed's Claude Agent. The entry
/// goes too when a setup made it, which the copy from before the first setup
/// shows.
fn zed_remove(text: &str, backup: Option<&str>) -> Result<String> {
    let root = parse_jsonc(Some(text))?;
    let current = root.to_serde_value().unwrap_or_default();
    if let Some(env) = lookup(&current, &ZED_ENV).and_then(Value::as_object) {
        for name in env.keys().filter(|name| is_claude_var(name)) {
            jsonc_remove(&root, &[ZED_ENV[0], ZED_ENV[1], ZED_ENV[2], name]);
        }
    }
    remove_if_empty(&root, &ZED_ENV);
    let entry = &ZED_ENV[..2];
    let made = backup.is_none_or(|b| jsonc_get(Some(b), entry).is_none());
    let current = root.to_serde_value().unwrap_or_default();
    if made && lookup(&current, entry) == Some(&json!({ "type": "registry" })) {
        jsonc_remove(&root, entry);
        remove_if_empty(&root, &entry[..1]);
    }
    Ok(root.to_string())
}

/// Adds the provider of `arc opencode` to an OpenCode config, with the model
/// that each agent starts on, and keeps the other settings and comments. The
/// key is a `{file:...}` reference, because the app does not get the
/// variable of `arc opencode`.
fn opencode_set(text: Option<&str>, plan: &Plan, key: &Path) -> Result<String> {
    let content = plan
        .env
        .get("OPENCODE_CONFIG_CONTENT")
        .context("the OpenCode plan has no config")?;
    let config: Value = serde_json::from_str(content)?;
    let mut provider = config["provider"][PROVIDER].clone();
    provider["options"]["apiKey"] = Value::from(format!("{{file:{}}}", key.display()));
    let root = parse_jsonc(text)?;
    jsonc_set(&root, &["provider", PROVIDER], &provider)?;
    for name in ["model", "small_model"] {
        if let Some(model) = config.get(name) {
            jsonc_set(&root, &[name], model)?;
        }
    }
    if let Some(agents) = config.get("agent").and_then(Value::as_object) {
        for (agent, settings) in agents {
            jsonc_set(&root, &["agent", agent, "model"], &settings["model"])?;
        }
    }
    Ok(root.to_string())
}

/// Takes the provider out of an OpenCode config. Each model setting that
/// still names the provider gets its value from the copy made before the
/// first setup, or goes when the copy has none.
fn opencode_remove(text: &str, backup: Option<&str>) -> Result<String> {
    let root = parse_jsonc(Some(text))?;
    let current = root.to_serde_value().unwrap_or_default();
    let before = backup
        .and_then(|b| parse_jsonc(Some(b)).ok())
        .and_then(|b| b.to_serde_value())
        .unwrap_or_default();
    let mut paths: Vec<Vec<String>> = vec![vec!["model".into()], vec!["small_model".into()]];
    if let Some(agents) = current.get("agent").and_then(Value::as_object) {
        paths.extend(
            agents
                .keys()
                .map(|agent| vec!["agent".into(), agent.clone(), "model".into()]),
        );
    }
    let prefix = format!("{PROVIDER}/");
    for path in &paths {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        let ours = lookup(&current, &path)
            .and_then(Value::as_str)
            .is_some_and(|model| model.starts_with(&prefix));
        if !ours {
            continue;
        }
        match lookup(&before, &path) {
            Some(old) => jsonc_set(&root, &path, old)?,
            None => {
                jsonc_remove(&root, &path);
                if let [agent_key, agent, _] = path[..] {
                    remove_if_empty(&root, &[agent_key, agent]);
                }
            }
        }
    }
    remove_if_empty(&root, &["agent"]);
    jsonc_remove(&root, &["provider", PROVIDER]);
    remove_if_empty(&root, &["provider"]);
    Ok(root.to_string())
}

/// Parses a JSON file that may hold comments. An empty or missing file is an
/// empty object.
fn parse_jsonc(text: Option<&str>) -> Result<CstRootNode> {
    let text = text.filter(|t| !t.trim().is_empty()).unwrap_or("{}\n");
    let root = CstRootNode::parse(text, &ParseOptions::default())
        .map_err(|e| anyhow!("the file is not valid JSON: {e}"))?;
    root.object_value()
        .context("the file is not a JSON object")?;
    Ok(root)
}

fn to_input(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(to_input).collect()),
        Value::Object(fields) => CstInputValue::Object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), to_input(value)))
                .collect(),
        ),
    }
}

/// The object at `path`, without making one.
fn object_at(root: &CstRootNode, path: &[&str]) -> Option<CstObject> {
    path.iter().try_fold(root.object_value()?, |object, name| {
        object.object_value(name)
    })
}

/// Sets the value at `path`, and makes each missing object on the way.
fn jsonc_set(root: &CstRootNode, path: &[&str], value: &Value) -> Result<()> {
    let (last, parents) = path.split_last().context("an empty path")?;
    let mut object = root
        .object_value()
        .context("the file is not a JSON object")?;
    for name in parents {
        object = object
            .object_value_or_create(name)
            .with_context(|| format!("`{name}` is not an object"))?;
    }
    match object.get(last) {
        Some(prop) => prop.set_value(to_input(value)),
        None => {
            object.append(last, to_input(value));
        }
    }
    Ok(())
}

fn jsonc_remove(root: &CstRootNode, path: &[&str]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    if let Some(prop) = object_at(root, parents).and_then(|object| object.get(last)) {
        prop.remove();
    }
}

/// Removes the object at `path` when it has no properties.
fn remove_if_empty(root: &CstRootNode, path: &[&str]) {
    if object_at(root, path).is_some_and(|object| object.properties().is_empty()) {
        jsonc_remove(root, path);
    }
}

fn lookup<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |value, name| value.get(name))
}

fn jsonc_get(text: Option<&str>, path: &[&str]) -> Option<Value> {
    let value = parse_jsonc(text).ok()?.to_serde_value()?;
    lookup(&value, path).cloned()
}

/// The third-party configuration of Claude Desktop, in the JSON form of its
/// Import configuration… window. The app runs `arc desktop key` for the key.
fn claude_config(base_url: &str, plan: &Plan, arc: &str) -> Value {
    let env = |name: &str| plan.env.get(name).map(str::to_string);
    let mut models: Vec<String> = vec![];
    for name in [
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    ] {
        if let Some(model) = env(name).filter(|m| !models.contains(m)) {
            models.push(model);
        }
    }
    let headers: Map<String, Value> = env("ANTHROPIC_CUSTOM_HEADERS")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_string(), Value::String(value.to_string())))
        .collect();
    let mut config = json!({
        "inferenceProvider": "gateway",
        "inferenceGatewayBaseUrl": base_url.trim_end_matches('/'),
        "inferenceGatewayAuthScheme": "bearer",
        "inferenceCredentialKind": "helper-script",
        "inferenceCredentialHelper": arc,
        "inferenceCredentialHelperArgs": KEY_ARGS,
        "inferenceModels": models,
    });
    if !headers.is_empty() {
        config["inferenceCustomHeaders"] = Value::Object(headers);
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness;

    fn codex_plan() -> Plan {
        let launch = Launch {
            base_url: "https://x.test",
            api_key: "",
            model: "architect.auto",
            cap_usd: Some(0.5),
            ..Launch::default()
        };
        harness::find("codex").unwrap().plan(&launch).unwrap()
    }

    fn claude_plan(key: &str) -> Plan {
        let launch = Launch {
            base_url: "https://x.test",
            api_key: key,
            model: "claude-opus-5-5",
            subagent_model: Some("architect.auto"),
            cap_usd: Some(0.5),
            ..Launch::default()
        };
        harness::find("claude-code").unwrap().plan(&launch).unwrap()
    }

    #[test]
    fn codex_gets_the_provider_of_arc_codex_and_a_key_command() {
        let old = "# mine\nmodel = \"gpt-6\"\napproval_policy = \"never\"\n\n[mcp_servers.x]\ncommand = \"x\"\n";
        let text = codex_set(Some(old), &codex_plan(), "/bin/arc").unwrap();
        let doc: DocumentMut = text.parse().unwrap();
        assert!(text.contains("# mine"));
        assert_eq!(doc["approval_policy"].as_str(), Some("never"));
        assert_eq!(doc["mcp_servers"]["x"]["command"].as_str(), Some("x"));
        assert_eq!(doc["model_provider"].as_str(), Some("architect"));
        assert_eq!(doc["model"].as_str(), Some("architect.auto"));
        let provider = &doc["model_providers"]["architect"];
        assert_eq!(provider["base_url"].as_str(), Some("https://x.test/v1"));
        assert!(provider.get("env_key").is_none());
        assert_eq!(provider["auth"]["command"].as_str(), Some("/bin/arc"));
        assert_eq!(
            provider["http_headers"]["x-architect-cap-usd"].as_str(),
            Some("0.50")
        );
        let again = codex_set(Some(&text), &codex_plan(), "/bin/arc").unwrap();
        assert_eq!(again, text, "a second setup changes nothing");
    }

    #[test]
    fn a_codex_removal_keeps_a_model_chosen_since() {
        let before = "# mine\nmodel = \"gpt-6\"\napproval_policy = \"never\"\n";
        let set = codex_set(Some(before), &codex_plan(), "/bin/arc").unwrap();
        let removed = codex_remove(&set, Some(before)).unwrap();
        assert_eq!(removed, before, "removal restores the file of before");
        let removed: DocumentMut = codex_remove(&set, None).unwrap().parse().unwrap();
        assert!(removed.get("model").is_none());
        assert!(removed.get("features").is_none());

        let changed = set.replace(
            "model_provider = \"architect\"",
            "model_provider = \"openai\"",
        );
        let kept: DocumentMut = codex_remove(&changed, Some(before))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(kept["model"].as_str(), Some("architect.auto"));
        assert_eq!(kept["model_provider"].as_str(), Some("openai"));
        assert!(kept.get("model_providers").is_none());
    }

    #[test]
    fn conductor_lists_the_env_file_once_and_removal_takes_it_out() {
        let env = Path::new("/h/.config/arc/conductor.env");
        let old = "\"$schema\" = \"https://conductor.build/schemas/settings.schema.json\"\nenvironment_variable_files = [\"/h/.env\"]\n";
        let set = conductor_set(Some(old), env).unwrap();
        assert_eq!(conductor_set(Some(&set), env).unwrap(), set);
        assert_eq!(
            conductor_files(&set),
            vec!["/h/.env".to_string(), env.display().to_string()]
        );
        let removed = conductor_remove(&set, env).unwrap();
        assert_eq!(conductor_files(&removed), vec!["/h/.env".to_string()]);
        assert!(conductor_set(None, env).unwrap().contains("conductor.env"));
    }

    #[test]
    fn the_conductor_env_file_has_the_variables_of_arc_claude() {
        let text = conductor_env(&claude_plan("sk-architect-k"));
        assert!(text.contains("ANTHROPIC_AUTH_TOKEN=\"sk-architect-k\""));
        assert!(text.contains("ANTHROPIC_BASE_URL=\"https://x.test\""));
        assert!(text.contains("ANTHROPIC_MODEL=\"cc.anthropic/claude-opus-5-5\""));
        assert!(text.contains("x-architect-cap-usd: 0.50"));
        assert!(
            text.contains("ANTHROPIC_API_KEY=\"\""),
            "Conductor starts Claude Code with the shell, which can hold an Anthropic key"
        );
        assert!(!text.contains("ARCHITECT_"));
        assert!(
            text.lines()
                .all(|l| l.starts_with('#') || l.matches('=').count() >= 1)
        );
        assert!(!redact(&text).contains("sk-architect-k"));
    }

    #[test]
    fn the_claude_desktop_file_names_the_helper_and_holds_no_key() {
        let plan = claude_plan("");
        let config = claude_config("https://x.test/", &plan, "/bin/arc");
        assert_eq!(config["inferenceProvider"], "gateway");
        assert_eq!(config["inferenceGatewayBaseUrl"], "https://x.test");
        assert_eq!(config["inferenceCredentialHelper"], "/bin/arc");
        assert_eq!(
            config["inferenceCredentialHelperArgs"],
            json!(["desktop", "key"])
        );
        assert_eq!(config["inferenceModels"][0], "cc.anthropic/claude-opus-5-5");
        assert_eq!(
            config["inferenceCustomHeaders"]["x-architect-cap-usd"],
            "0.50"
        );
        assert!(config.get("inferenceGatewayApiKey").is_none());
    }

    fn opencode_plan() -> Plan {
        let launch = Launch {
            base_url: "https://x.test",
            api_key: "sk-architect-k",
            model: "architect.auto",
            subagent_model: Some("glm-5.3"),
            ..Launch::default()
        };
        harness::find("opencode").unwrap().plan(&launch).unwrap()
    }

    #[test]
    fn opencode_gets_the_provider_with_a_key_file_and_keeps_comments() {
        let before = "{\n  // mine\n  \"model\": \"anthropic/claude-sonnet-5-5\",\n  \"theme\": \"dark\",\n}\n";
        let key = Path::new("/h/.config/arc/opencode.key");
        let text = opencode_set(Some(before), &opencode_plan(), key).unwrap();
        assert!(text.contains("// mine"));
        assert!(!text.contains("sk-architect-k"));
        let value = jsonc_get(Some(&text), &[]).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["model"], "architect/architect.auto");
        assert_eq!(value["small_model"], "architect/glm-5.3");
        assert_eq!(value["agent"]["explore"]["model"], "architect/glm-5.3");
        let provider = &value["provider"]["architect"];
        assert_eq!(provider["options"]["baseURL"], "https://x.test/v1");
        assert_eq!(
            provider["options"]["apiKey"],
            "{file:/h/.config/arc/opencode.key}"
        );
        assert!(value.get("instructions").is_none());
        assert_eq!(
            opencode_set(Some(&text), &opencode_plan(), key).unwrap(),
            text,
            "a second setup changes nothing"
        );

        let removed = opencode_remove(&text, Some(before)).unwrap();
        assert!(removed.contains("// mine"));
        assert_eq!(
            jsonc_get(Some(&removed), &[]).unwrap(),
            jsonc_get(Some(before), &[]).unwrap(),
            "removal restores the settings of before"
        );
    }

    #[test]
    fn an_opencode_removal_keeps_a_model_chosen_since() {
        let key = Path::new("/k");
        let set = opencode_set(None, &opencode_plan(), key).unwrap();
        let changed = set.replace("\"architect/architect.auto\"", "\"openai/gpt-6\"");
        let value = jsonc_get(Some(&opencode_remove(&changed, None).unwrap()), &[]).unwrap();
        assert_eq!(value["model"], "openai/gpt-6");
        assert!(value.get("small_model").is_none());
        assert!(value.get("agent").is_none());
        assert!(value.get("provider").is_none());
    }

    #[test]
    fn zed_gets_the_variables_of_arc_claude_on_its_claude_agent() {
        let before = "// Zed settings\n{\n  \"theme\": \"One Dark\",\n  \"agent_servers\": {\n    \"claude-acp\": { \"type\": \"registry\", \"env\": { \"MY_VAR\": \"1\" } }\n  }\n}\n";
        let text = zed_set(Some(before), &claude_plan("sk-architect-k")).unwrap();
        assert!(text.contains("// Zed settings"));
        let env = jsonc_get(Some(&text), &ZED_ENV).unwrap();
        assert_eq!(env["MY_VAR"], "1");
        assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "sk-architect-k");
        assert_eq!(env["ANTHROPIC_BASE_URL"], "https://x.test");
        assert!(env.get("ARCHITECT_BASE_URL").is_none());
        assert!(!redact(&text).contains("sk-architect-k"));

        let removed = zed_remove(&text, Some(before)).unwrap();
        assert_eq!(
            jsonc_get(Some(&removed), &[]).unwrap(),
            jsonc_get(Some(before), &[]).unwrap()
        );
        let plain = "{\n  \"theme\": \"One Dark\"\n}\n";
        let fresh = zed_set(Some(plain), &claude_plan("k")).unwrap();
        let value = jsonc_get(Some(&fresh), &[]).unwrap();
        assert_eq!(value["agent_servers"]["claude-acp"]["type"], "registry");
        assert_eq!(zed_remove(&fresh, Some(plain)).unwrap(), plain);
    }

    fn herdr_agents() -> Vec<&'static Tool> {
        ["claude-code", "opencode"]
            .iter()
            .map(|id| harness::find(id).unwrap())
            .collect()
    }

    #[test]
    fn herdr_gets_one_entry_per_agent_and_keeps_the_other_entries() {
        let entries = herdr_entries(&herdr_agents(), "/bin/arc", None, Some(0.5), |icon| {
            icon == "claude.svg"
        });
        let before = "{\n  // mine\n  \"programs\": {\n    \"lazygit\": { \"name\": \"Git\" },\n    \"arc-mine\": { \"run\": [\"my-arc\"] },\n    \"arc-claude-cheap\": { \"run\": [\"arc\", \"claude\", \"--cap\", \"0.1\"] },\n    \"arc-goose\": { \"run\": [\"/old/arc\", \"goose\"] }\n  },\n  \"shells\": [\"xonsh\"]\n}\n";
        let text = herdr_set(Some(before), &entries).unwrap();
        assert!(text.contains("// mine"));
        let value = jsonc_get(Some(&text), &[]).unwrap();
        let programs = &value["programs"];
        assert_eq!(programs["lazygit"]["name"], "Git");
        assert_eq!(programs["arc-mine"]["run"][0], "my-arc", "not an arc entry");
        assert_eq!(
            programs["arc-claude-cheap"]["run"][3], "0.1",
            "a person's own name for an entry that runs arc"
        );
        assert!(
            programs.get("arc-goose").is_none(),
            "an agent that is gone loses its entry"
        );
        assert_eq!(value["shells"][0], "xonsh");
        let claude = &programs["arc-claude-code"];
        assert_eq!(claude["name"], "Claude Code (Architect)");
        assert_eq!(claude["icon"], "icons/claude.svg");
        assert_eq!(claude["run"], json!(["/bin/arc", "claude", "--cap", "0.5"]));
        assert!(programs["arc-opencode"].get("icon").is_none());
        assert!(!text.contains("sk-"));
        assert_eq!(
            herdr_set(Some(&text), &entries).unwrap(),
            text,
            "a second setup changes nothing"
        );

        let removed = herdr_remove(&text).unwrap();
        let value = jsonc_get(Some(&removed), &[]).unwrap();
        assert_eq!(
            value["programs"],
            json!({
                "lazygit": { "name": "Git" },
                "arc-mine": { "run": ["my-arc"] },
                "arc-claude-cheap": { "run": ["arc", "claude", "--cap", "0.1"] }
            })
        );
        let fresh = herdr_set(None, &entries).unwrap();
        assert_eq!(
            jsonc_get(Some(&herdr_remove(&fresh).unwrap()), &[]).unwrap(),
            json!({})
        );
    }
}
